//! `POST /api/v1/sync/reviews`: the reviews and undos of a device, also ones made offline
//! (F07-R03, F07-R10, F13-R01). One transaction, one answer per item. It gives back dates only,
//! so it is not closed during an exam. A device whose clock is off says so with `sent_at`, and
//! its times are corrected. Items, card ids and op ids are never logged.

use std::borrow::Cow;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value, json};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use super::body::{parse_object, read_body_up_to};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use crate::app::AppState;
use crate::store::reviews::{self, Item, NewReview, NewUndo};
use crate::sync::DeviceClock;
use crate::vocab::{Game, Memory, Rating};

/// 500 items are about 110 KB.
const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_ITEMS: usize = 500;

const REVIEW_FIELDS: [&str; 7] = [
    "op_id",
    "card_id",
    "memory",
    "game",
    "rating",
    "elapsed_ms",
    "reviewed_at",
];
const UNDO_FIELDS: [&str; 3] = ["op_id", "undo_op_id", "reviewed_at"];

fn refused(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

/// The fields of one item; their errors are named `items[i].name`.
struct ItemReader<'a> {
    index: usize,
    map: &'a Map<String, Value>,
    errors: &'a mut Vec<FieldError>,
}

impl ItemReader<'_> {
    fn refuse(&mut self, name: &str, code: &str) {
        let field = format!("items[{}].{name}", self.index);
        self.errors.push(FieldError::new(&field, code));
    }

    fn unknown_keys(&mut self, allowed: &[&str]) {
        let map = self.map;
        for name in map.keys().filter(|name| !allowed.contains(&name.as_str())) {
            self.refuse(name, "UNKNOWN_FIELD");
        }
    }

    /// A required field that `read` understands.
    fn required<T>(&mut self, name: &str, read: impl Fn(&Value) -> Option<T>) -> Option<T> {
        let Some(value) = self.map.get(name) else {
            self.refuse(name, "REQUIRED");
            return None;
        };
        let found = read(value);
        if found.is_none() {
            self.refuse(name, "INVALID");
        }
        found
    }
}

fn id_of(value: &Value) -> Option<Uuid> {
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

/// Cut to microseconds, what the database keeps.
pub(super) fn time_of(value: &Value) -> Option<OffsetDateTime> {
    let at = OffsetDateTime::parse(value.as_str()?, &Rfc3339)
        .ok()?
        .checked_to_offset(UtcOffset::UTC)?;
    at.replace_nanosecond(at.nanosecond() / 1000 * 1000).ok()
}

/// A device that slept on a card reports more than the column holds: that is the longest time.
fn elapsed_of(value: &Value) -> Option<i32> {
    value
        .as_u64()
        .map(|ms| i32::try_from(ms).unwrap_or(i32::MAX))
}

fn review_of(reader: &mut ItemReader<'_>) -> Option<Item> {
    reader.unknown_keys(&REVIEW_FIELDS);
    let op_id = reader.required("op_id", id_of);
    let card_id = reader.required("card_id", id_of);
    let memory = reader.required("memory", |value| value.as_str().and_then(Memory::parse));
    let game = reader.required("game", |value| value.as_str().and_then(Game::parse));
    let rating = reader.required("rating", |value| value.as_str().and_then(Rating::parse));
    let elapsed_ms = reader.required("elapsed_ms", elapsed_of);
    let reviewed_at = reader.required("reviewed_at", time_of);
    Some(Item::Review(NewReview {
        op_id: op_id?,
        card_id: card_id?,
        memory: memory?,
        game: game?,
        rating: rating?,
        elapsed_ms: elapsed_ms?,
        reviewed_at: reviewed_at?,
    }))
}

fn undo_of(reader: &mut ItemReader<'_>) -> Option<Item> {
    reader.unknown_keys(&UNDO_FIELDS);
    let op_id = reader.required("op_id", id_of);
    let undo_op_id = reader.required("undo_op_id", id_of);
    let reviewed_at = reader.required("reviewed_at", time_of);
    Some(Item::Undo(NewUndo {
        op_id: op_id?,
        undo_op_id: undo_op_id?,
        reviewed_at: reviewed_at?,
    }))
}

/// The correction for the device clock of a call whose body is `map`.
pub(super) fn clock_of(map: &Map<String, Value>, now: OffsetDateTime) -> ApiResult<DeviceClock> {
    let sent_at = match map.get("sent_at") {
        None => None,
        Some(value) => Some(time_of(value).ok_or_else(|| refused("sent_at", "INVALID"))?),
    };
    Ok(DeviceClock::measure(sent_at, now))
}

/// The bytes that name a call. A device that sends a call again reads its clock again, so
/// `sent_at` is not part of them.
pub(super) fn without_sent_at(bytes: &[u8]) -> Cow<'_, [u8]> {
    let Ok(mut map) = serde_json::from_slice::<Map<String, Value>>(bytes) else {
        return Cow::Borrowed(bytes);
    };
    if map.remove("sent_at").is_none() {
        return Cow::Borrowed(bytes);
    }
    serde_json::to_vec(&map).map_or(Cow::Borrowed(bytes), Cow::Owned)
}

/// Every item of the batch, or the errors of all the bad ones: then nothing is applied and the
/// device sends them one by one.
fn items_of(bytes: &[u8], now: OffsetDateTime) -> ApiResult<(Vec<Item>, DeviceClock)> {
    let map = parse_object(bytes, &["items", "sent_at"])?;
    let clock = clock_of(&map, now)?;
    let list = match map.get("items") {
        Some(Value::Array(list)) if !list.is_empty() => list,
        Some(Value::Array(_)) | None => return Err(refused("items", "REQUIRED")),
        Some(_) => return Err(refused("items", "INVALID")),
    };
    if list.len() > MAX_ITEMS {
        return Err(refused("items", "TOO_MANY"));
    }
    let mut errors = Vec::new();
    let mut items = Vec::with_capacity(list.len());
    for (index, value) in list.iter().enumerate() {
        let Value::Object(map) = value else {
            errors.push(FieldError::new(&format!("items[{index}]"), "INVALID"));
            continue;
        };
        let mut reader = ItemReader {
            index,
            map,
            errors: &mut errors,
        };
        let item = if map.contains_key("undo_op_id") {
            undo_of(&mut reader)
        } else {
            review_of(&mut reader)
        };
        items.extend(item);
    }
    if errors.is_empty() {
        Ok((items, clock))
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

async fn apply(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let now = state.clock.now();
    let (items, clock) = items_of(bytes, now)?;
    let mut tx = state.pool.begin().await?;
    let outcome = reviews::record_from(&mut tx, user_id, &items, clock, now)
        .await
        .map_err(store_error)?;
    tx.commit().await?;

    let rejected: Vec<Value> = outcome
        .rejected
        .iter()
        .map(|(op_id, reason)| json!({"op_id": op_id, "code": reason.code()}))
        .collect();
    // A memory whose reviews were all taken back has no date to give.
    let states: Vec<Value> = outcome
        .states
        .iter()
        .filter_map(|touched| {
            let due_at = touched.due_at?.format(&Rfc3339).ok()?;
            Some(json!({
                "card_id": touched.card_id,
                "memory": touched.memory.as_str(),
                "due_at": due_at,
            }))
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({
            "applied": outcome.applied,
            "duplicates": outcome.duplicates,
            "rejected": rejected,
            "states": states,
        }),
    ))
}

/// `POST /api/v1/sync/reviews`.
pub async fn sync_reviews(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body_up_to(body, MAX_BODY_BYTES).await.ok_or_else(|| {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            code::PAYLOAD_TOO_LARGE,
            "The request body is too large.",
        )
    })?;
    let named = without_sent_at(&bytes);
    let call = Call {
        scope: user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &named,
    };
    idempotent::run(&state, call, || apply(&state, user_id, &bytes)).await
}
