//! Import of a word list (F07-R01): a preview that says what each row is, then one save of the
//! new rows. Neither shows a meaning the learner did not write, so both work during an exam.
//! The list is the learner's own text and an untrusted file: never logged, never followed.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use time::Duration;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, read_body_up_to};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use crate::app::AppState;
use crate::cards::{self, Saved};
use crate::store::cards::lock_deck;
use crate::store::imports as store;
use crate::vocab::card::{Draft, Origin};
use crate::vocab::headword_key;
use crate::vocab::import::{self, ImportError, RawRow, Status};
use crate::vocab::xlsx;
use crate::wordbook;

const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_TEXT_CHARS: usize = 300_000;
const MAX_DATA_CHARS: usize = 900_000;
const KEPT_FOR: Duration = Duration::hours(24);

fn too_large() -> ApiError {
    ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE", "Too large")
        .with_detail("The list is too large.")
}

fn refused(error: ImportError) -> ApiError {
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    match error {
        ImportError::TooManyRows => ApiError::new(status, "TOO_MANY_ROWS", "Too many rows")
            .with_detail("A list has at most 1000 rows."),
        ImportError::BadFile => ApiError::new(status, "BAD_FILE", "The file cannot be read")
            .with_detail("Send a spreadsheet saved as .xlsx with the words in the first column."),
    }
}

fn field_error(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

async fn body_of(body: Body) -> ApiResult<Bytes> {
    read_body_up_to(body, MAX_BODY_BYTES)
        .await
        .ok_or_else(too_large)
}

enum Source {
    Paste(String),
    Csv(String),
    Xlsx(String),
}

/// `{kind: paste|csv, text}` or `{kind: xlsx, data_base64}`.
fn source_of(bytes: &[u8]) -> ApiResult<Source> {
    let map = parse_object(bytes, &["kind", "text", "data_base64"])?;
    let mut reader = FieldReader::new();
    let kind = reader.string(&map, "kind").and_then(|kind| {
        let known = matches!(kind, "paste" | "csv" | "xlsx").then_some(kind);
        if known.is_none() {
            reader.invalid("kind");
        }
        known
    });
    reader.finish()?;
    let kind = kind.ok_or_else(|| field_error("kind", "INVALID"))?;
    let (name, other, max) = if kind == "xlsx" {
        ("data_base64", "text", MAX_DATA_CHARS)
    } else {
        ("text", "data_base64", MAX_TEXT_CHARS)
    };
    if map.contains_key(other) {
        return Err(field_error(other, "UNKNOWN_FIELD"));
    }
    let content = content_of(&map, name, max)?;
    Ok(match kind {
        "paste" => Source::Paste(content),
        "csv" => Source::Csv(content),
        _ => Source::Xlsx(content),
    })
}

fn content_of(map: &Map<String, Value>, name: &str, max: usize) -> ApiResult<String> {
    let mut reader = FieldReader::new();
    let content = reader.string(map, name).map(str::to_owned);
    reader.finish()?;
    let content = content.filter(|content| !content.is_empty());
    let content = content.ok_or_else(|| field_error(name, "INVALID"))?;
    if content.chars().count() > max {
        return Err(too_large());
    }
    Ok(content)
}

fn rows_of(source: Source) -> Result<Vec<RawRow>, ImportError> {
    let rows = match source {
        Source::Paste(text) => import::paste(&text)?,
        Source::Csv(text) => import::csv(&text)?,
        Source::Xlsx(data) => {
            let bytes = STANDARD.decode(data).map_err(|_| ImportError::BadFile)?;
            xlsx::rows(&bytes)?
        }
    };
    import::data_rows(rows)
}

/// `POST /api/v1/cards/imports`: what the list holds. Nothing becomes a card yet.
pub async fn preview(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = body_of(body).await?;
    let call = Call {
        scope: user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        let source = source_of(&bytes)?;
        // Unpacking a file takes long enough to hold up other requests. A reader that gives up
        // on a broken file must not take the request with it.
        let rows = tokio::task::spawn_blocking(move || rows_of(source))
            .await
            .unwrap_or(Err(ImportError::BadFile))
            .map_err(refused)?;
        let saved = store::saved_words(&state.pool, user_id, &import::word_keys(&rows))
            .await
            .map_err(store_error)?;
        let rows = import::check(&rows, &saved);
        let now = state.clock.now();
        let (import_id, expires_at) = (state.ids.next_id(), now + KEPT_FOR);
        store::insert(&state.pool, user_id, import_id, &rows, now, expires_at)
            .await
            .map_err(store_error)?;
        let count = |status: Status| rows.iter().filter(|row| row.status == status).count();
        Ok(Reply::json(
            StatusCode::CREATED,
            json!({
                "import_id": import_id,
                "expires_at": expires_at.format(&Rfc3339).unwrap_or_default(),
                "new_count": count(Status::New),
                "dup_count": count(Status::Dup),
                "error_count": count(Status::Error),
                "rows": rows,
            }),
        ))
    })
    .await
}

struct Choice {
    deck_id: Option<Uuid>,
    skip: HashSet<u32>,
}

fn choice_of(bytes: &[u8]) -> ApiResult<Choice> {
    let map = parse_object(bytes, &["deck_id", "skip_rows"])?;
    let deck_id = match map.get("deck_id") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .and_then(|text| Uuid::parse_str(text).ok())
                .ok_or_else(|| field_error("deck_id", "INVALID"))?,
        ),
    };
    let skip = match map.get("skip_rows") {
        None => HashSet::new(),
        Some(value) => value
            .as_array()
            .filter(|numbers| numbers.len() <= import::MAX_ROWS)
            .and_then(|numbers| {
                numbers
                    .iter()
                    .map(|number| {
                        let number = number.as_u64().filter(|number| *number >= 1)?;
                        u32::try_from(number).ok()
                    })
                    .collect()
            })
            .ok_or_else(|| field_error("skip_rows", "INVALID"))?,
    };
    Ok(Choice { deck_id, skip })
}

/// `POST /api/v1/cards/imports/{import_id}/commit`: the new rows become cards, all or none.
pub async fn commit(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(import_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let import_id = parse_id(&import_id)?;
    let bytes = body_of(body).await?;
    let call = Call {
        scope: user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        save_list(&state, user_id, import_id, choice_of(&bytes)?).await
    })
    .await
}

async fn save_list(
    state: &AppState,
    user_id: Uuid,
    import_id: Uuid,
    choice: Choice,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let preview = store::lock(&mut tx, user_id, import_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if preview.committed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "ALREADY_COMMITTED",
            "Already imported",
        )
        .with_detail("This preview was already saved."));
    }
    if preview.expires_at <= now {
        return Err(
            ApiError::new(StatusCode::CONFLICT, "IMPORT_EXPIRED", "Preview expired")
                .with_detail("Make a new preview."),
        );
    }
    if let Some(deck_id) = choice.deck_id
        && !lock_deck(&mut tx, user_id, deck_id)
            .await
            .map_err(store_error)?
    {
        return Err(ApiError::not_found());
    }

    let wanted: Vec<_> = preview
        .rows
        .iter()
        .filter(|row| row.status == Status::New && !choice.skip.contains(&row.n))
        .filter_map(|row| Some((row.headword.as_deref()?, row.meaning_vi.clone())))
        .collect();
    // One read of the dictionary for the whole list.
    let keys: BTreeSet<String> = wanted.iter().map(|(word, _)| headword_key(word)).collect();
    let keys: Vec<String> = keys.into_iter().collect();
    let entries = wordbook::find(&mut tx, &keys).await.map_err(store_error)?;

    let (mut created, mut merged) = (0_usize, 0_usize);
    for (word, meaning_vi) in &wanted {
        let request = cards::Request {
            headword: (*word).to_owned(),
            draft: Draft {
                meaning_vi: meaning_vi.clone(),
                ..Draft::default()
            },
            context: None,
            deck_id: choice.deck_id,
            use_memory: false,
            origin: Origin::Import,
        };
        let found = entries.get(&headword_key(word)).map(Vec::as_slice);
        let saved = cards::save(state, &mut tx, user_id, &request, found.unwrap_or_default())
            .await
            .map_err(super::cards::save_error)?;
        match saved {
            Saved::Created(_) => created += 1,
            Saved::Merged(_) => merged += 1,
        }
    }
    store::mark_committed(&mut tx, user_id, import_id, now)
        .await
        .map_err(store_error)?;
    tx.commit().await?;
    let skipped = preview.rows.len() - created - merged;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"created": created, "merged": merged, "skipped": skipped}),
    ))
}
