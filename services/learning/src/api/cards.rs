//! The cards of the learner (F07-R01, R05, R07, R12, F13-R01). Calls that show a word meaning
//! are closed while the learner has any exam open (F02-R08, F02-R18), before anything is read
//! and before a stored answer is replayed. Every query carries the caller's `user_id`; a record
//! of someone else is a `404`. Words, sentences, meanings and notes are never logged.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use crate::app::AppState;
use crate::card_audio;
use crate::cards::{self, SaveError, Saved, view};
use crate::content::ContentError;
use crate::patterns::InstanceCursor;
use crate::store::card_audio as sounds;
use crate::store::cards::{self as store, Added, CardRow, FieldRow, Filter, NewContext};
use crate::vocab::card::{
    self, Draft, Field, FieldValue, MAX_CONTEXTS, MAX_MEANING_CHARS, MAX_SENTENCE_CHARS, Origin,
    PARTS_OF_SPEECH, Source,
};
use crate::vocab::headword_key;
use crate::wordbook;

const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;
const MAX_QUERY_CHARS: usize = 100;
const MAX_OPS: usize = 20;
/// Recordings shown for one word.
const CLIPS: u32 = 20;
const CONTENT_RETRY_SECONDS: u64 = 5;

/// Refuses while the learner has an exam open.
pub(super) async fn words_open(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    if state.lock.any_open(user_id).await {
        return Err(problems::words_locked());
    }
    Ok(())
}

pub(super) fn refused(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

pub(super) fn invalid(field: &str) -> ApiError {
    refused(field, "INVALID")
}

pub(super) fn save_error(error: SaveError) -> ApiError {
    match error {
        SaveError::UnknownSense => refused("sense_id", "UNKNOWN_SENSE"),
        SaveError::DeckNotFound => ApiError::not_found(),
        SaveError::TooManySentences => refused("contexts", "TOO_MANY"),
        SaveError::Store(error) => store_error(error),
    }
}

/// A write that is kept by its key; the path carries the card (and the query, where the call
/// depends on it).
pub(super) async fn write<F, Fut>(
    state: &AppState,
    user_id: Uuid,
    method: &'static str,
    path: &str,
    headers: &HeaderMap,
    body: &Bytes,
    action: F,
) -> ApiResult<Response>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ApiResult<Reply>>,
{
    let call = Call {
        scope: user_id,
        method,
        path,
        headers,
        body,
    };
    idempotent::run(state, call, action).await
}

/// The `Card` of a live card, or `404`.
async fn card_reply(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    card_id: Uuid,
    status: StatusCode,
) -> ApiResult<Reply> {
    let card = cards::read(conn, user_id, card_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    Ok(Reply::json(status, card))
}

/// The learner's live card, locked until the transaction ends.
async fn lock_live(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    card_id: Uuid,
) -> ApiResult<CardRow> {
    store::lock(tx, user_id, card_id)
        .await
        .map_err(store_error)?
        .filter(|card| card.deleted_at.is_none())
        .ok_or_else(ApiError::not_found)
}

fn optional_uuid(reader: &mut FieldReader, map: &Map<String, Value>, field: &str) -> Option<Uuid> {
    let value = map.get(field)?;
    let id = value.as_str().and_then(|text| Uuid::parse_str(text).ok());
    if id.is_none() {
        reader.invalid(field);
    }
    id
}

fn optional_bool(reader: &mut FieldReader, map: &Map<String, Value>, field: &str) -> Option<bool> {
    let value = map.get(field)?.as_bool();
    if value.is_none() {
        reader.invalid(field);
    }
    value
}

/// A meaning the learner typed; blank is the same as none.
fn meaning(reader: &mut FieldReader, map: &Map<String, Value>, field: &str) -> Option<String> {
    let text = map
        .get(field)?
        .as_str()
        .and_then(|text| card::clean(text, true))
        .filter(|text| text.chars().count() <= MAX_MEANING_CHARS);
    if text.is_none() {
        reader.invalid(field);
    }
    text.filter(|text| !text.is_empty())
}

const CONTEXT_FIELDS: [&str; 6] = [
    "sentence",
    "source_kind",
    "section_id",
    "attempt_id",
    "start_ms",
    "end_ms",
];

/// A sentence to keep with a card; `prefix` names it inside a larger body.
fn context_of(
    map: &Map<String, Value>,
    prefix: &str,
    id: Uuid,
    errors: &mut Vec<FieldError>,
) -> Option<NewContext> {
    let before = errors.len();
    let mut refuse = |field: &str, code: &str| {
        errors.push(FieldError::new(&format!("{prefix}{field}"), code));
    };
    let sentence = match map.get("sentence") {
        None => {
            refuse("sentence", "REQUIRED");
            None
        }
        Some(value) => {
            let text = value
                .as_str()
                .and_then(|text| card::clean(text, true))
                .filter(|text| (1..=MAX_SENTENCE_CHARS).contains(&text.chars().count()));
            if text.is_none() {
                refuse("sentence", "INVALID");
            }
            text
        }
    };
    let source_kind = match map.get("source_kind") {
        None => {
            refuse("source_kind", "REQUIRED");
            None
        }
        Some(value) => {
            let origin = value.as_str().and_then(Origin::parse);
            if origin.is_none() {
                refuse("source_kind", "INVALID");
            }
            origin
        }
    };
    let mut id_of = |field: &str| {
        let value = map.get(field)?;
        let id = value.as_str().and_then(|text| Uuid::parse_str(text).ok());
        if id.is_none() {
            refuse(field, "INVALID");
        }
        id
    };
    let section_id = id_of("section_id");
    let attempt_id = id_of("attempt_id");
    let mut time_of = |field: &str| {
        let value = map.get(field)?;
        let time = value
            .as_i64()
            .and_then(|ms| i32::try_from(ms).ok())
            .filter(|ms| *ms >= 0);
        if time.is_none() {
            refuse(field, "INVALID");
        }
        time
    };
    let start = time_of("start_ms");
    let end = time_of("end_ms");
    let times = match (map.contains_key("start_ms"), map.contains_key("end_ms")) {
        (false, false) => None,
        (true, false) => {
            refuse("end_ms", "REQUIRED");
            None
        }
        (false, true) => {
            refuse("start_ms", "REQUIRED");
            None
        }
        (true, true) => match (start, end) {
            (Some(start), Some(end)) if end < start => {
                refuse("end_ms", "INVALID");
                None
            }
            (start, end) => start.zip(end),
        },
    };
    if errors.len() > before {
        return None;
    }
    Some(NewContext {
        id,
        sentence: sentence?,
        source_kind: source_kind?,
        section_id,
        attempt_id,
        times,
    })
}

const CREATE_FIELDS: [&str; 8] = [
    "headword",
    "sense_id",
    "pos",
    "meaning_vi",
    "meaning_en",
    "context",
    "deck_id",
    "use_memory",
];

fn create_request(state: &AppState, bytes: &[u8]) -> ApiResult<cards::Request> {
    let map = parse_object(bytes, &CREATE_FIELDS)?;
    request_of(state, &map)
}

/// The card of a `CreateCardRequest`; any other key is the caller's to refuse.
pub(super) fn request_of(state: &AppState, map: &Map<String, Value>) -> ApiResult<cards::Request> {
    if map.keys().any(|key| !CREATE_FIELDS.contains(&key.as_str())) {
        return Err(invalid("card"));
    }
    let mut reader = FieldReader::new();
    let headword = reader.string(map, "headword").and_then(|text| {
        let word = card::headword(text);
        if word.is_none() {
            reader.invalid("headword");
        }
        word
    });
    let pos = map.get("pos").and_then(|value| {
        let pos = value.as_str().filter(|pos| PARTS_OF_SPEECH.contains(pos));
        if pos.is_none() {
            reader.invalid("pos");
        }
        pos.map(str::to_owned)
    });
    let draft = Draft {
        sense_id: optional_uuid(&mut reader, map, "sense_id"),
        pos,
        meaning_vi: meaning(&mut reader, map, "meaning_vi"),
        meaning_en: meaning(&mut reader, map, "meaning_en"),
    };
    let context = if map.contains_key("context") {
        reader
            .object(map, "context", &CONTEXT_FIELDS)
            .and_then(|inner| {
                let mut errors = Vec::new();
                let context = context_of(inner, "context.", state.ids.next_id(), &mut errors);
                reader.extend(errors);
                context
            })
    } else {
        None
    };
    let deck_id = optional_uuid(&mut reader, map, "deck_id");
    let use_memory = optional_bool(&mut reader, map, "use_memory").unwrap_or(false);
    reader.finish()?;
    let origin = context
        .as_ref()
        .map_or(Origin::Manual, |context| context.source_kind);
    Ok(cards::Request {
        headword: headword.ok_or_else(|| invalid("headword"))?,
        draft,
        context,
        deck_id,
        use_memory,
        origin,
    })
}

/// `POST /api/v1/cards`.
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
        let request = create_request(&state, &bytes)?;
        let key = headword_key(&request.headword);
        let mut tx = state.pool.begin().await?;
        let entries = wordbook::find(&mut tx, std::slice::from_ref(&key))
            .await
            .map_err(store_error)?
            .remove(&key)
            .unwrap_or_default();
        let saved = cards::save(&state, &mut tx, user_id, &request, &entries)
            .await
            .map_err(save_error)?;
        let reply = match saved {
            Saved::Created(id) => card_reply(&mut tx, user_id, id, StatusCode::CREATED).await?,
            Saved::Merged(id) => {
                let card = cards::read(&mut tx, user_id, id)
                    .await
                    .map_err(store_error)?
                    .ok_or_else(ApiError::not_found)?;
                Reply::json(StatusCode::OK, json!({"card": card, "merged_into": id}))
            }
        };
        tx.commit().await?;
        Ok(reply)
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
            "deck_id" => {
                filter.deck_id = Some(Uuid::parse_str(&value).map_err(|_| invalid("deck_id"))?);
            }
            "needs_check" => {
                filter.needs_check = Some(value.parse().map_err(|_| invalid("needs_check"))?);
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

/// `GET /api/v1/cards`: newest first.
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
    let ids: Vec<Uuid> = rows.iter().map(|card| card.id).collect();
    let memories = store::memories_of(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let items: Vec<Value> = rows
        .iter()
        .map(|card| {
            let of_card = memories.get(&card.id).map(Vec::as_slice);
            view::summary_json(card, of_card.unwrap_or_default())
        })
        .collect();
    let next_cursor = rows.last().filter(|_| has_more).map(|card| {
        InstanceCursor {
            at: card.created_at,
            id: card.id,
        }
        .encode()
    });
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}),
    )
    .into_response())
}

/// `GET /api/v1/cards/{card_id}`.
pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(card_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
    let mut conn = state.pool.acquire().await?;
    let mut card = cards::read(&mut conn, user_id, card_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    sounds::request(&mut conn, user_id, &[card_id], state.clock.now())
        .await
        .map_err(store_error)?;
    let ready = sounds::ready(&mut conn, user_id, &[card_id])
        .await
        .map_err(store_error)?;
    drop(conn);
    let urls = card_audio::links(&state, user_id, &ready, &[card_id]).await;
    card_audio::put(&mut card, urls.get(&card_id));
    Ok(Reply::json(StatusCode::OK, card).into_response())
}

pub(super) struct EditOp {
    field: Field,
    base_revision: i32,
    /// `None` restores the previous version.
    value: Option<FieldValue>,
}

impl EditOp {
    pub(super) fn field(&self) -> Field {
        self.field
    }
}

fn edit_op(item: &Value) -> Option<EditOp> {
    let map = item.as_object()?;
    let allowed = ["field", "base_revision", "value", "restore_previous"];
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return None;
    }
    let field = Field::parse(map.get("field")?.as_str()?)?;
    let base_revision = i32::try_from(map.get("base_revision")?.as_i64()?)
        .ok()
        .filter(|revision| *revision >= 0)?;
    let restore = match map.get("restore_previous") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let value = match (map.get("value"), restore) {
        (Some(value), false) => Some(card::parse_value(field, value)?),
        (None, true) => None,
        _ => return None,
    };
    Some(EditOp {
        field,
        base_revision,
        value,
    })
}

fn edit_ops(bytes: &[u8]) -> ApiResult<Vec<EditOp>> {
    let map = parse_object(bytes, &["ops"])?;
    let mut reader = FieldReader::new();
    let items = reader.array(&map, "ops").cloned();
    reader.finish()?;
    let items = items.ok_or_else(|| invalid("ops"))?;
    ops_of(&items)
}

/// The field edits of one card: 1 to 20, each field once.
pub(super) fn ops_of(items: &[Value]) -> ApiResult<Vec<EditOp>> {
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

/// `PATCH /api/v1/cards/{card_id}`: field by field; a field changed elsewhere in the meantime
/// is a conflict of its own and the others still apply (F13-R01).
pub async fn update(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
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

async fn apply_ops(
    state: &AppState,
    user_id: Uuid,
    card_id: Uuid,
    ops: Vec<EditOp>,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let found = store::lock(&mut tx, user_id, card_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if found.deleted_at.is_some() {
        return Err(deleted_but_edited());
    }
    let edited = edit_fields(&mut tx, user_id, &found, ops, now).await?;
    if edited.applied {
        store::bump(&mut tx, user_id, card_id, now)
            .await
            .map_err(store_error)?;
    }
    let card = cards::read(&mut tx, user_id, card_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"card": card, "conflicts": edited.conflicts}),
    ))
}

/// What a set of field edits did.
pub(super) struct Edited {
    /// The `CardConflict` of each field changed elsewhere in the meantime.
    pub conflicts: Vec<Value>,
    pub applied: bool,
}

/// Edits a card the caller has locked, field by field. The card's own revision is the
/// caller's to raise.
pub(super) async fn edit_fields(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    found: &CardRow,
    ops: Vec<EditOp>,
    now: time::OffsetDateTime,
) -> ApiResult<Edited> {
    let card_id = found.id;
    let fields = store::fields_of(tx, user_id, card_id)
        .await
        .map_err(store_error)?;
    let mut content = found.content.clone();
    let mut conflicts = Vec::new();
    let mut applied = false;
    for op in ops {
        let row = fields.get(&op.field);
        let current = row.map_or(0, |row| row.revision);
        if op.base_revision != current {
            conflicts.push(json!({"field": op.field.as_str(), "current_revision": current}));
            continue;
        }
        let (value, source) = match op.value {
            Some(value) => (value, Source::User),
            None => row
                .and_then(|row| row.previous.as_ref())
                .and_then(|previous| {
                    let source = Source::parse(previous.get("source")?.as_str()?)?;
                    let value = FieldValue::stored(op.field, previous.get("value")?);
                    Some((value, source))
                })
                .ok_or_else(|| refused("ops", "NOTHING_TO_RESTORE"))?,
        };
        let old_source = row.map_or(Source::Original, |row| row.source);
        let next = FieldRow {
            source,
            revision: current.saturating_add(1),
            previous: Some(json!({
                "value": content.get(op.field).to_json(),
                "source": old_source.as_str(),
            })),
        };
        content.set(op.field, value);
        store::put_field(tx, user_id, card_id, op.field, &next)
            .await
            .map_err(store_error)?;
        applied = true;
    }
    if applied {
        store::save_content(tx, user_id, card_id, &content, now)
            .await
            .map_err(store_error)?;
    }
    Ok(Edited { conflicts, applied })
}

fn deleted_but_edited() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "DELETED_BUT_EDITED",
        "The card changed on another device",
    )
    .with_detail("Keep the edited card, or delete it again from its current version.")
}

/// `DELETE /api/v1/cards/{card_id}?revision=`: a soft delete. It shows nothing, so it also works
/// during an exam.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let card_id = parse_id(&card_id)?;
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
            store::set_deleted(&mut tx, user_id, card_id, Some(now))
                .await
                .map_err(store_error)?;
            store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?;
            tx.commit().await?;
        }
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    };
    write(&state, user_id, "DELETE", path, &headers, &body, action).await
}

/// `POST /api/v1/cards/{card_id}/restore`.
pub async fn restore(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
    let bytes = read_body(body).await?;
    let action = || async {
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        let found = store::lock(&mut tx, user_id, card_id)
            .await
            .map_err(store_error)?
            .ok_or_else(ApiError::not_found)?;
        if found.deleted_at.is_some() {
            let restored = store::set_deleted(&mut tx, user_id, card_id, None)
                .await
                .map_err(store_error)?;
            if !restored {
                return Err(refused("card_id", "DUPLICATE"));
            }
            store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?;
        }
        let reply = card_reply(&mut tx, user_id, card_id, StatusCode::OK).await?;
        tx.commit().await?;
        Ok(reply)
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

/// `POST /api/v1/cards/{card_id}/contexts`.
pub async fn add_context(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
    let bytes = read_body(body).await?;
    let action = || async {
        let map = parse_object(&bytes, &CONTEXT_FIELDS)?;
        let mut errors = Vec::new();
        let context = context_of(&map, "", state.ids.next_id(), &mut errors);
        let context = context.ok_or_else(|| ApiError::from(Problem::validation(errors)))?;
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        lock_live(&mut tx, user_id, card_id).await?;
        let added = store::add_context(&mut tx, user_id, card_id, &context, MAX_CONTEXTS, now)
            .await
            .map_err(store_error)?;
        match added {
            Added::Added => store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?,
            Added::Known => {}
            Added::Full => return Err(refused("contexts", "TOO_MANY")),
        }
        let reply = card_reply(&mut tx, user_id, card_id, StatusCode::CREATED).await?;
        tx.commit().await?;
        Ok(reply)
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

/// `POST /api/v1/cards/{card_id}/state`: known, suspended, active and the "use" memory
/// (F07-R12, F07-R03).
pub async fn set_state(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
    let bytes = read_body(body).await?;
    let action = || async {
        let map = parse_object(&bytes, &["state", "use_memory"])?;
        let mut reader = FieldReader::new();
        let wanted = map.get("state").and_then(|value| {
            let wanted = value
                .as_str()
                .filter(|state| matches!(*state, "active" | "known" | "suspended"));
            if wanted.is_none() {
                reader.invalid("state");
            }
            wanted
        });
        let use_memory = optional_bool(&mut reader, &map, "use_memory");
        reader.finish()?;
        if wanted.is_none() && use_memory.is_none() {
            return Err(refused("state", "REQUIRED"));
        }
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        let found = lock_live(&mut tx, user_id, card_id).await?;
        let mut changed = false;
        if let Some(wanted) = wanted.filter(|wanted| *wanted != found.state) {
            store::set_state(&mut tx, user_id, card_id, wanted)
                .await
                .map_err(store_error)?;
            changed = true;
        }
        if let Some(enabled) = use_memory {
            changed |= store::set_use_memory(&mut tx, user_id, card_id, enabled)
                .await
                .map_err(store_error)?;
        }
        if changed {
            store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?;
        }
        let reply = card_reply(&mut tx, user_id, card_id, StatusCode::OK).await?;
        tx.commit().await?;
        Ok(reply)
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

/// `POST /api/v1/cards/{card_id}/verify-cambridge`: the learner checked the meaning there.
pub async fn verify(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
    let bytes = read_body(body).await?;
    let action = || async {
        let map = parse_object(&bytes, &["verified"])?;
        let verified = map
            .get("verified")
            .and_then(Value::as_bool)
            .ok_or_else(|| invalid("verified"))?;
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        let found = lock_live(&mut tx, user_id, card_id).await?;
        if verified != found.cambridge_checked_at.is_some() {
            store::set_verified(&mut tx, user_id, card_id, verified.then_some(now))
                .await
                .map_err(store_error)?;
            store::bump(&mut tx, user_id, card_id, now)
                .await
                .map_err(store_error)?;
        }
        let reply = card_reply(&mut tx, user_id, card_id, StatusCode::OK).await?;
        tx.commit().await?;
        Ok(reply)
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

/// `POST /api/v1/cards/{card_id}/autofill`: fill the empty fields again. It shows nothing, so it
/// also works during an exam.
pub async fn autofill(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(card_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let card_id = parse_id(&card_id)?;
    let bytes = read_body(body).await?;
    let action = || async {
        let mut tx = state.pool.begin().await?;
        let found = lock_live(&mut tx, user_id, card_id).await?;
        if found.autofill != "pending" {
            cards::ask_fill(&state, &mut tx, user_id, card_id)
                .await
                .map_err(store_error)?;
        }
        tx.commit().await?;
        Ok(Reply::json(
            StatusCode::ACCEPTED,
            json!({"state": "pending"}),
        ))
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

/// `GET /api/v1/cards/{card_id}/clips`: the word in the recordings of the learner (F07-R05).
pub async fn clips(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(card_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let card_id = parse_id(&card_id)?;
    let mut conn = state.pool.acquire().await?;
    let found = store::find(&mut conn, user_id, card_id)
        .await
        .map_err(store_error)?
        .filter(|card| card.deleted_at.is_none())
        .ok_or_else(ApiError::not_found)?;
    drop(conn);
    let clips = if card::is_searchable(&found.headword) {
        match state
            .content
            .word_clips(user_id, &found.headword, CLIPS)
            .await
        {
            Ok(clips) => clips,
            Err(ContentError::NotFound | ContentError::NoTranscript) => Vec::new(),
            Err(ContentError::Unavailable) => {
                return Err(problems::try_again(CONTENT_RETRY_SECONDS));
            }
        }
    } else {
        Vec::new()
    };
    let items: Vec<Value> = clips
        .into_iter()
        .map(|clip| {
            json!({
                "section_id": clip.section_id,
                "version_id": clip.version_id,
                "sentence_id": clip.sentence_id,
                "test_title": clip.test_title,
                "text": clip.text,
                "accent": clip.accent,
                "audio_url": clip.audio.url,
                "expires_at": clip.audio.expires_at,
                "start_ms": clip.start_ms,
                "end_ms": clip.end_ms,
            })
        })
        .collect();
    let body = json!({"items": items, "youglish_allowed": state.youglish_allowed});
    Ok(Reply::json(StatusCode::OK, body)
        .with_header(header::CACHE_CONTROL, "private, no-store")
        .into_response())
}
