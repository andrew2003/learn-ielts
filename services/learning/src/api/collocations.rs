//! The learner's collocations (F07-R20, R21, R29). Calls that show a meaning are closed while the
//! learner has any exam open (F02-R18). Every query carries the caller's `user_id`; a record of
//! someone else is a `404`. Phrases, sentences, meanings and notes are never logged.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::Problem;
use common::taxonomy::Topic;
use serde_json::{Map, Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::cards::{invalid, refused, words_open, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::cards::view;
use crate::patterns::InstanceCursor;
use crate::store::cards::{self as card_store, Added, Inserted, NewCard, NewContext};
use crate::store::collocations::{self as store, Collocation, Details, Filter};
use crate::store::sentence_checks as checks;
use crate::vocab::card::{self, MAX_CONTEXTS, MAX_MEANING_CHARS, MAX_NOTE_CHARS, Origin};
use crate::vocab::collocation::{
    self, L1Match, MAX_PAIRING_CHARS, MAX_VARIANT_CHARS, MAX_VARIANTS, Pattern, Register,
};
use crate::vocab::headword_key;

const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;
const MAX_QUERY_CHARS: usize = 100;
const MAX_OPS: usize = 20;
const MAX_WRONG_PAIRS: i64 = 10;

const CREATE_FIELDS: [&str; 12] = [
    "phrase",
    "pattern",
    "meaning_vi",
    "meaning_en",
    "example",
    "source_kind",
    "section_id",
    "topic",
    "register",
    "l1_match",
    "wrong_pairing",
    "variants",
];

/// The `Collocation` of a live one, or `404`.
async fn read(conn: &mut PgConnection, user_id: Uuid, card_id: Uuid) -> ApiResult<Value> {
    let found = store::find(conn, user_id, card_id)
        .await
        .map_err(store_error)?
        .filter(|found| found.deleted_at.is_none())
        .ok_or_else(ApiError::not_found)?;
    let ids = [card_id];
    let memories = card_store::memories_of(conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let contexts = card_store::contexts_of(conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let mut collocation = view::collocation_json(
        &found,
        memories
            .get(&card_id)
            .map(Vec::as_slice)
            .unwrap_or_default(),
        contexts
            .get(&card_id)
            .map(Vec::as_slice)
            .unwrap_or_default(),
    );
    let check = checks::latest(conn, user_id, card_id)
        .await
        .map_err(store_error)?;
    if let Some(check) = check {
        collocation["sentence_check"] = view::sentence_check_json(&check);
    }
    Ok(collocation)
}

/// Trimmed text of 1 to `max` characters.
fn limited(text: &str, many_lines: bool, max: usize) -> Option<String> {
    card::clean(text, many_lines).filter(|text| (1..=max).contains(&text.chars().count()))
}

fn text(value: &Value, many_lines: bool, max: usize) -> Option<String> {
    value
        .as_str()
        .and_then(|text| limited(text, many_lines, max))
}

fn variants(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()
        .filter(|items| items.len() <= MAX_VARIANTS)?
        .iter()
        .map(|item| text(item, false, MAX_VARIANT_CHARS))
        .collect()
}

/// A field of a body; a value that `parse` does not take is named in the reader.
fn optional<T>(
    reader: &mut FieldReader,
    map: &Map<String, Value>,
    field: &str,
    parse: impl FnOnce(&Value) -> Option<T>,
) -> Option<T> {
    let value = map.get(field).map(parse)?;
    if value.is_none() {
        reader.invalid(field);
    }
    value
}

fn required<T>(
    reader: &mut FieldReader,
    map: &Map<String, Value>,
    field: &str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Option<T> {
    let value = reader.string(map, field).map(parse)?;
    if value.is_none() {
        reader.invalid(field);
    }
    value
}

struct NewPhrase {
    card: NewCard,
    details: Details,
    example: Option<NewContext>,
}

fn create_request(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<NewPhrase> {
    let map = parse_object(bytes, &CREATE_FIELDS)?;
    let mut reader = FieldReader::new();
    let phrase = required(&mut reader, &map, "phrase", collocation::phrase);
    let pattern = required(&mut reader, &map, "pattern", Pattern::parse);
    let meaning_vi = required(&mut reader, &map, "meaning_vi", |meaning| {
        limited(meaning, true, MAX_MEANING_CHARS)
    });
    let meaning_en = optional(&mut reader, &map, "meaning_en", |value| {
        text(value, true, MAX_MEANING_CHARS)
    });
    let example = optional(&mut reader, &map, "example", |value| {
        text(value, true, card::MAX_SENTENCE_CHARS)
    });
    let source_kind = optional(&mut reader, &map, "source_kind", |value| {
        Origin::parse(value.as_str()?)
            .filter(|origin| !matches!(origin, Origin::Deck | Origin::Import))
    })
    .unwrap_or(Origin::Manual);
    let section_id = optional(&mut reader, &map, "section_id", |value| {
        Uuid::parse_str(value.as_str()?).ok()
    });
    let topic = optional(&mut reader, &map, "topic", |value| {
        value
            .as_str()
            .filter(|code| Topic::parse(code).is_some())
            .map(str::to_owned)
    });
    let register = optional(&mut reader, &map, "register", |value| {
        Register::parse(value.as_str()?)
    });
    let l1_match = optional(&mut reader, &map, "l1_match", |value| {
        L1Match::parse(value.as_str()?)
    });
    let wrong_pairing = optional(&mut reader, &map, "wrong_pairing", |value| {
        text(value, false, MAX_PAIRING_CHARS)
    });
    let variants = optional(&mut reader, &map, "variants", variants);
    reader.finish()?;

    let (Some(phrase), Some(pattern), Some(meaning_vi)) = (phrase, pattern, meaning_vi) else {
        return Err(invalid("phrase"));
    };
    if let Some(example) = &example
        && !collocation::is_used_in(&phrase, example)
    {
        return Err(refused("example", "PHRASE_NOT_IN_SENTENCE"));
    }
    let verb_key = collocation::verb_key(&phrase, pattern);
    Ok(NewPhrase {
        card: NewCard {
            id: state.ids.next_id(),
            user_id,
            headword: phrase,
            sense_id: None,
            pos: None,
            ipa_uk: None,
            ipa_us: None,
            meaning_vi: Some(meaning_vi),
            meaning_en,
            word_family: Vec::new(),
            topic,
            cefr: None,
            note: None,
            needs_check: false,
            use_memory: true,
            origin: source_kind,
        },
        details: Details {
            pattern,
            l1_match: l1_match.unwrap_or(L1Match::Unknown),
            register,
            wrong_pairing,
            variants: variants.unwrap_or_default(),
            verb_key,
            source: match source_kind {
                Origin::Listening | Origin::Reading => "lesson",
                Origin::Error => "error",
                Origin::Manual | Origin::Deck | Origin::Import => "manual",
            },
        },
        example: example.map(|sentence| NewContext {
            id: state.ids.next_id(),
            sentence,
            source_kind,
            section_id,
            attempt_id: None,
            times: None,
        }),
    })
}

async fn create_phrase(state: &AppState, user_id: Uuid, request: NewPhrase) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let inserted = store::insert(&mut tx, &request.card, &request.details, now)
        .await
        .map_err(store_error)?;
    let (id, merged) = match inserted {
        Inserted::Created(id) => (id, false),
        Inserted::Exists(id) => (id, true),
    };
    if let Some(example) = &request.example {
        store::lock(&mut tx, user_id, id)
            .await
            .map_err(store_error)?
            .ok_or_else(ApiError::not_found)?;
        let added = card_store::add_context(&mut tx, user_id, id, example, MAX_CONTEXTS, now)
            .await
            .map_err(store_error)?;
        match added {
            Added::Added if merged => card_store::bump(&mut tx, user_id, id, now)
                .await
                .map_err(store_error)?,
            Added::Added | Added::Known => {}
            Added::Full => return Err(refused("contexts", "TOO_MANY")),
        }
    }
    let collocation = read(&mut tx, user_id, id).await?;
    tx.commit().await?;
    Ok(if merged {
        Reply::json(
            StatusCode::OK,
            json!({"collocation": collocation, "merged_into": id}),
        )
    } else {
        Reply::json(StatusCode::CREATED, collocation)
    })
}

/// `POST /api/v1/collocations`: a phrase that is already saved gets the sentence.
pub async fn create(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let bytes = read_body(body).await?;
    let action = || async {
        let request = create_request(&state, user_id, &bytes)?;
        create_phrase(&state, user_id, request).await
    };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

fn list_query(uri: &Uri) -> ApiResult<(Filter, usize)> {
    let mut filter = Filter::default();
    let mut limit = DEFAULT_LIMIT;
    let mut cursor = None;
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "limit" => {
                limit = value
                    .parse()
                    .ok()
                    .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                    .ok_or_else(|| invalid("limit"))?;
            }
            "q" => {
                let part = headword_key(&value);
                if part.is_empty()
                    || part.chars().count() > MAX_QUERY_CHARS
                    || part.chars().any(char::is_control)
                {
                    return Err(invalid("q"));
                }
                filter.contains = Some(part);
            }
            "state" => {
                if !matches!(value.as_str(), "active" | "known" | "suspended") {
                    return Err(invalid("state"));
                }
                filter.state = Some(value);
            }
            "pattern" => {
                filter.pattern = Some(Pattern::parse(&value).ok_or_else(|| invalid("pattern"))?);
            }
            "l1_match" => {
                filter.l1_match = Some(L1Match::parse(&value).ok_or_else(|| invalid("l1_match"))?);
            }
            "cursor" => cursor = Some(value),
            _ => {}
        }
    }
    if let Some(cursor) = cursor {
        let at = InstanceCursor::decode(&cursor)
            .ok_or_else(|| ApiError::from(Problem::bad_request("The cursor is not valid.")))?;
        filter.after = Some((at.at, at.id));
    }
    Ok((filter, limit))
}

/// `GET /api/v1/collocations`: newest first.
pub async fn list(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let (filter, limit) = list_query(&uri)?;
    let mut conn = state.pool.acquire().await?;
    // One more row than asked tells whether there is a next page.
    let mut rows = store::list(&mut conn, user_id, &filter, limit + 1)
        .await
        .map_err(store_error)?;
    let has_more = rows.len() > limit;
    rows.truncate(limit);
    let ids: Vec<Uuid> = rows.iter().map(|found| found.id).collect();
    let memories = card_store::memories_of(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let items: Vec<Value> = rows
        .iter()
        .map(|found| {
            let of_card = memories.get(&found.id).map(Vec::as_slice);
            view::collocation_summary_json(found, of_card.unwrap_or_default())
        })
        .collect();
    let next_cursor = rows.last().filter(|_| has_more).map(|found| {
        InstanceCursor {
            at: found.created_at,
            id: found.id,
        }
        .encode()
    });
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}),
    )
    .into_response())
}

/// `GET /api/v1/collocations/{collocation_id}`.
pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(collocation_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&collocation_id)?;
    let mut conn = state.pool.acquire().await?;
    let collocation = read(&mut conn, user_id, card_id).await?;
    Ok(Reply::json(StatusCode::OK, collocation).into_response())
}

/// A new value of one field. The phrase and its pattern cannot change.
enum Change {
    MeaningVi(String),
    MeaningEn(Option<String>),
    Topic(Option<String>),
    Register(Option<Register>),
    L1Match(L1Match),
    WrongPairing(Option<String>),
    Variants(Vec<String>),
    Note(Option<String>),
    State(String),
    Listen(bool),
}

/// `null` and blank text empty an optional field.
fn emptied<T>(value: &Value, parse: impl FnOnce(&Value) -> Option<T>) -> Option<Option<T>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) if text.trim().is_empty() => Some(None),
        other => parse(other).map(Some),
    }
}

fn change(field: &str, value: &Value) -> Option<Change> {
    Some(match field {
        "meaning_vi" => Change::MeaningVi(text(value, true, MAX_MEANING_CHARS)?),
        "meaning_en" => Change::MeaningEn(emptied(value, |value| {
            text(value, true, MAX_MEANING_CHARS)
        })?),
        "topic" => Change::Topic(emptied(value, |value| {
            let code = value.as_str().filter(|code| Topic::parse(code).is_some());
            code.map(str::to_owned)
        })?),
        "register" => Change::Register(emptied(value, |value| Register::parse(value.as_str()?))?),
        "l1_match" => Change::L1Match(L1Match::parse(value.as_str()?)?),
        "wrong_pairing" => Change::WrongPairing(emptied(value, |value| {
            text(value, false, MAX_PAIRING_CHARS)
        })?),
        "variants" => Change::Variants(match value {
            Value::Null => Vec::new(),
            other => variants(other)?,
        }),
        "note" => Change::Note(emptied(value, |value| text(value, true, MAX_NOTE_CHARS))?),
        "state" => Change::State(
            value
                .as_str()
                .filter(|state| matches!(*state, "active" | "known" | "suspended"))?
                .to_owned(),
        ),
        "listen" => Change::Listen(value.as_bool()?),
        _ => return None,
    })
}

struct EditOp {
    field: String,
    base_revision: i32,
    change: Change,
}

fn edit_op(item: &Value) -> Option<EditOp> {
    let map = item.as_object()?;
    let allowed = ["field", "base_revision", "value"];
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return None;
    }
    let field = map.get("field")?.as_str()?;
    let base_revision = i32::try_from(map.get("base_revision")?.as_i64()?)
        .ok()
        .filter(|revision| *revision >= 0)?;
    Some(EditOp {
        change: change(field, map.get("value")?)?,
        field: field.to_owned(),
        base_revision,
    })
}

fn edit_ops(bytes: &[u8]) -> ApiResult<Vec<EditOp>> {
    let map = parse_object(bytes, &["ops"])?;
    let mut reader = FieldReader::new();
    let items = reader.array(&map, "ops").cloned();
    reader.finish()?;
    let items = items.ok_or_else(|| invalid("ops"))?;
    if items.is_empty() || items.len() > MAX_OPS {
        return Err(invalid("ops"));
    }
    let mut ops: Vec<EditOp> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let op = edit_op(item)
            .filter(|op| ops.iter().all(|other| other.field != op.field))
            .ok_or_else(|| invalid(&format!("ops[{index}]")))?;
        ops.push(op);
    }
    Ok(ops)
}

/// Applies one change; the new value of the "listen" switch, which is not kept on the row.
fn apply(found: &mut Collocation, change: Change) -> Option<bool> {
    match change {
        Change::MeaningVi(value) => found.meaning_vi = Some(value),
        Change::MeaningEn(value) => found.meaning_en = value,
        Change::Topic(value) => found.topic = value,
        Change::Register(value) => found.register = value,
        Change::L1Match(value) => found.l1_match = value,
        Change::WrongPairing(value) => found.wrong_pairing = value,
        Change::Variants(value) => found.variants = value,
        Change::Note(value) => found.note = value,
        Change::State(value) => found.state = value,
        Change::Listen(enabled) => return Some(enabled),
    }
    None
}

fn deleted_but_edited() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "DELETED_BUT_EDITED",
        "The collocation changed on another device",
    )
    .with_detail("Keep the edited collocation, or delete it again from its current version.")
}

async fn apply_ops(
    state: &AppState,
    user_id: Uuid,
    card_id: Uuid,
    ops: Vec<EditOp>,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let mut found = store::lock(&mut tx, user_id, card_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if found.deleted_at.is_some() {
        return Err(deleted_but_edited());
    }
    let mut conflicts = Vec::new();
    let mut applied = false;
    for op in ops {
        let current = found.revisions.get(&op.field).copied().unwrap_or(0);
        if op.base_revision != current {
            conflicts.push(json!({"field": op.field, "current_revision": current}));
            continue;
        }
        if let Some(listen) = apply(&mut found, op.change) {
            store::set_listen(&mut tx, user_id, card_id, listen)
                .await
                .map_err(store_error)?;
        }
        found.revisions.insert(op.field, current.saturating_add(1));
        applied = true;
    }
    if applied {
        store::save(&mut tx, user_id, &found, now)
            .await
            .map_err(store_error)?;
        card_store::bump(&mut tx, user_id, card_id, now)
            .await
            .map_err(store_error)?;
    }
    let collocation = read(&mut tx, user_id, card_id).await?;
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"collocation": collocation, "conflicts": conflicts}),
    ))
}

/// `PATCH /api/v1/collocations/{collocation_id}`: field by field, like a card.
pub async fn update(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(collocation_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&collocation_id)?;
    let bytes = read_body(body).await?;
    let action = || async { apply_ops(&state, user_id, card_id, edit_ops(&bytes)?).await };
    write(
        &state,
        user_id,
        "PATCH",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

/// `DELETE /api/v1/collocations/{collocation_id}?revision=`: a soft delete, also during an exam.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(collocation_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let card_id = parse_id(&collocation_id)?;
    let revision = query_pairs(&uri)
        .into_iter()
        .find(|(name, _)| name == "revision")
        .and_then(|(_, value)| value.parse::<i32>().ok())
        .filter(|revision| *revision >= 0);
    let path = uri
        .path_and_query()
        .map_or(uri.path(), |path| path.as_str());
    let body = Bytes::new();
    let action = || async {
        let revision = revision.ok_or_else(|| invalid("revision"))?;
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        let found = store::lock(&mut tx, user_id, card_id)
            .await
            .map_err(store_error)?
            .ok_or_else(ApiError::not_found)?;
        if found.deleted_at.is_none() {
            if found.revision != revision {
                return Err(deleted_but_edited());
            }
            card_store::set_deleted(&mut tx, user_id, card_id, Some(now))
                .await
                .map_err(store_error)?;
            card_store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?;
            tx.commit().await?;
        }
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    };
    write(&state, user_id, "DELETE", path, &headers, &body, action).await
}

/// `POST /api/v1/collocations/{collocation_id}/restore`.
pub async fn restore(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(collocation_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&collocation_id)?;
    let bytes = read_body(body).await?;
    let action = || async {
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        let found = store::lock(&mut tx, user_id, card_id)
            .await
            .map_err(store_error)?
            .ok_or_else(ApiError::not_found)?;
        if found.deleted_at.is_some() {
            let restored = card_store::set_deleted(&mut tx, user_id, card_id, None)
                .await
                .map_err(store_error)?;
            if !restored {
                return Err(refused("collocation_id", "DUPLICATE"));
            }
            card_store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?;
        }
        let collocation = read(&mut tx, user_id, card_id).await?;
        tx.commit().await?;
        Ok(Reply::json(StatusCode::OK, collocation))
    };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

/// `GET /api/v1/progress/collocations`: open during an exam, as the contract says. It shows
/// counts and the learner's own wrong pairs, never a meaning.
pub async fn progress(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let mut conn = state.pool.acquire().await?;
    let standings = store::standings(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let (mut learning, mut remembered) = (0, 0);
    for standing in standings {
        let in_review = card::stage(&[(standing.use_reps, standing.use_stability, true)]);
        if standing.state == "known" || in_review == "review" {
            remembered += 1;
        } else if standing.state == "active" && standing.started {
            learning += 1;
        }
    }
    let wrong_pairs: Vec<Value> = store::wrong_pairs(&mut conn, user_id, MAX_WRONG_PAIRS)
        .await
        .map_err(store_error)?
        .into_iter()
        .map(|pair| {
            json!({
                "collocation_id": pair.card_id,
                "phrase": pair.phrase,
                "typed": pair.typed,
                "count": pair.count,
            })
        })
        .collect();
    let body = json!({
        "learning": learning,
        "remembered": remembered,
        // Writing is not graded yet, so no use of a phrase in an essay is known.
        "used_in_writing": 0,
        "wrong_pairs": wrong_pairs,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
