//! `/api/v1/sync/changes`: what changed in the learner's cards since a cursor, and the changes a
//! device made offline (F13-R01, F13-R03, F13-R07). Each op runs in its own transaction and its
//! `op_id` makes it count once. Both are closed during an exam. Words, meanings, notes and
//! answers are never logged.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value, json};
use sqlx::pool::PoolConnection;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::body::{parse_object, query_pairs, read_body_up_to};
use super::caller::UserCaller;
use super::cards::{invalid, refused, words_open};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use super::{sync, sync_cards, sync_grammar};
use crate::app::AppState;
use crate::card_audio;
use crate::cards;
use crate::identity::profile;
use crate::store::StoreError;
use crate::store::card_audio as sounds;
use crate::store::sync::{self as store, OfflineReview};
use crate::sync::{CLOCK_LEEWAY, DeviceClock, decode_cursor, encode_cursor};

const MAX_BODY_BYTES: usize = 512 * 1024;
const MAX_OPS: usize = 200;
const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 200;
/// Keys every op has.
const COMMON_KEYS: [&str; 3] = ["op", "op_id", "at"];

/// Cards with the links to their sounds.
pub(super) struct Sounded {
    /// A deleted card is absent.
    pub cards: HashMap<Uuid, Value>,
    /// The sounds that got a link, in the order of the cards asked.
    pub audio_ids: Vec<Uuid>,
}

/// Reads the `Card` of each of these cards. The connection is given back before `ai-media` is
/// asked for the links.
pub(super) async fn cards_with_sound(
    state: &AppState,
    user_id: Uuid,
    mut conn: PoolConnection<Postgres>,
    card_ids: &[Uuid],
) -> ApiResult<Sounded> {
    let mut found = cards::read_many(&mut conn, user_id, card_ids)
        .await
        .map_err(store_error)?;
    let ready = sounds::ready(&mut conn, user_id, card_ids)
        .await
        .map_err(store_error)?;
    drop(conn);
    let urls = card_audio::links_of_many(state, user_id, &ready, card_ids).await;
    for (card_id, card) in &mut found {
        card_audio::put(card, urls.get(card_id));
    }
    let audio_ids = card_ids
        .iter()
        .filter_map(|card_id| Some((ready.get(card_id)?, urls.get(card_id)?)))
        .flat_map(|(of_card, links)| {
            of_card
                .iter()
                .filter(|(accent, _)| links.of(*accent).is_some())
                .map(|(_, audio_id)| *audio_id)
        })
        .collect();
    Ok(Sounded {
        cards: found,
        audio_ids,
    })
}

/// `?since=&limit=`: the position to read after and the page size.
fn feed_query(uri: &Uri) -> ApiResult<(i64, usize)> {
    let mut since = 0;
    let mut limit = DEFAULT_LIMIT;
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "since" => since = decode_cursor(&value).ok_or_else(|| invalid("since"))?,
            "limit" => {
                limit = value
                    .parse()
                    .ok()
                    .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                    .ok_or_else(|| invalid("limit"))?;
            }
            _ => {}
        }
    }
    Ok((since, limit))
}

/// `GET /api/v1/sync/changes`.
pub async fn changes(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let (since, limit) = feed_query(&uri)?;
    let mut conn = state.pool.acquire().await?;
    // One more than asked tells whether there is a next page.
    let more = i64::try_from(limit + 1).unwrap_or(i64::MAX);
    let mut rows = store::changes_after(&mut conn, user_id, since, more)
        .await
        .map_err(store_error)?;
    let has_more = rows.len() > limit;
    rows.truncate(limit);
    let next = rows.last().map_or(since, |(seq, _)| *seq);
    let card_ids: Vec<Uuid> = rows.iter().map(|(_, card_id)| *card_id).collect();
    let mut sounded = cards_with_sound(&state, user_id, conn, &card_ids).await?;
    let changes: Vec<Value> = card_ids
        .iter()
        .map(|card_id| match sounded.cards.remove(card_id) {
            Some(card) => json!({"kind": "card_upserted", "card": card}),
            None => json!({"kind": "card_deleted", "card_id": card_id}),
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"changes": changes, "next": encode_cursor(next), "has_more": has_more}),
    )
    .into_response())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    CardCreate,
    CardEdit,
    CardDelete,
    GrammarAnswer,
}

impl Kind {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "card_create" => Some(Self::CardCreate),
            "card_edit" => Some(Self::CardEdit),
            "card_delete" => Some(Self::CardDelete),
            "grammar_answer" => Some(Self::GrammarAnswer),
            _ => None,
        }
    }

    /// The keys of the op besides the common ones.
    fn keys(self) -> &'static [&'static str] {
        match self {
            Self::CardCreate => &["card_id", "card"],
            Self::CardEdit => &["card_id", "edits"],
            Self::CardDelete => &["card_id", "base_revision"],
            Self::GrammarAnswer => &["exercise_id", "value"],
        }
    }
}

struct Op {
    op_id: Uuid,
    kind: Kind,
    map: Map<String, Value>,
}

/// The ops of a call. An op that cannot be named refuses the whole call; what else is wrong
/// with an op is its own.
fn envelope(bytes: &[u8], now: OffsetDateTime) -> ApiResult<(Vec<Op>, DeviceClock)> {
    let mut map = parse_object(bytes, &["ops", "sent_at"])?;
    let clock = sync::clock_of(&map, now)?;
    let list = match map.remove("ops") {
        Some(Value::Array(list)) if !list.is_empty() => list,
        Some(Value::Array(_)) | None => return Err(refused("ops", "REQUIRED")),
        Some(_) => return Err(invalid("ops")),
    };
    if list.len() > MAX_OPS {
        return Err(refused("ops", "TOO_MANY"));
    }
    let mut errors = Vec::new();
    let mut ops = Vec::with_capacity(list.len());
    for (index, value) in list.into_iter().enumerate() {
        let Value::Object(map) = value else {
            errors.push(FieldError::new(&format!("ops[{index}]"), "INVALID"));
            continue;
        };
        let op_id = map
            .get("op_id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok());
        let kind = map.get("op").and_then(Value::as_str).and_then(Kind::parse);
        if op_id.is_none() {
            errors.push(FieldError::new(&format!("ops[{index}].op_id"), "INVALID"));
        }
        if kind.is_none() {
            errors.push(FieldError::new(&format!("ops[{index}].op"), "INVALID"));
        }
        if let (Some(op_id), Some(kind)) = (op_id, kind) {
            ops.push(Op { op_id, kind, map });
        }
    }
    if errors.is_empty() {
        Ok((ops, clock))
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

/// Why an op is not applied.
#[derive(Debug, Clone, Copy)]
pub(super) enum Rejection {
    Invalid,
    NotFound,
    /// The device may send it again when that time has come.
    FutureTime,
}

impl Rejection {
    fn code(self) -> &'static str {
        match self {
            Self::Invalid => "INVALID",
            Self::NotFound => "NOT_FOUND",
            Self::FutureTime => "FUTURE_TIME",
        }
    }
}

pub(super) enum OpError {
    /// Nothing of this op is kept; the others go on.
    Rejected(Rejection),
    /// The call fails.
    Failed(ApiError),
}

impl From<Rejection> for OpError {
    fn from(rejection: Rejection) -> Self {
        Self::Rejected(rejection)
    }
}

impl From<ApiError> for OpError {
    fn from(error: ApiError) -> Self {
        Self::Failed(error)
    }
}

impl From<StoreError> for OpError {
    fn from(error: StoreError) -> Self {
        Self::Failed(store_error(error))
    }
}

impl From<sqlx::Error> for OpError {
    fn from(error: sqlx::Error) -> Self {
        Self::Failed(error.into())
    }
}

/// What an applied op answers besides that it was applied. It is kept with the op, and
/// answered again when the op is sent again.
#[derive(Default)]
pub(super) struct Outcome {
    /// The card of the op became one the learner already had.
    pub merged_into: Option<(Uuid, Uuid)>,
    /// The card, the kind of conflict and the `CardConflict`s.
    pub conflict: Option<(Uuid, &'static str, Vec<Value>)>,
    /// The offline review a grammar answer went into; not part of the reply.
    pub review: Option<OfflineReview>,
}

impl Outcome {
    fn into_json(self, op_id: Uuid) -> Value {
        let merged = self.merged_into.map(|(card_id, merged_into)| {
            json!({"op_id": op_id, "card_id": card_id, "merged_into": merged_into})
        });
        let conflict = self.conflict.map(|(card_id, kind, fields)| {
            json!({"op_id": op_id, "card_id": card_id, "kind": kind, "fields": fields})
        });
        json!({"merged": merged, "conflict": conflict})
    }
}

/// The `SyncResult`.
#[derive(Default)]
struct Answer {
    applied: Vec<Uuid>,
    duplicates: Vec<Uuid>,
    rejected: Vec<Value>,
    conflicts: Vec<Value>,
    merged: Vec<Value>,
}

impl Answer {
    fn take(&mut self, outcome: &Value) {
        for (key, list) in [
            ("merged", &mut self.merged),
            ("conflict", &mut self.conflicts),
        ] {
            if let Some(entry) = outcome.get(key).filter(|entry| !entry.is_null()) {
                list.push(entry.clone());
            }
        }
    }
}

/// When the op was made, by the server's clock.
fn time_of_op(
    op: &Op,
    clock: DeviceClock,
    now: OffsetDateTime,
) -> Result<OffsetDateTime, Rejection> {
    let allowed = |key: &str| COMMON_KEYS.contains(&key) || op.kind.keys().contains(&key);
    if !op.map.keys().all(|key| allowed(key)) {
        return Err(Rejection::Invalid);
    }
    let at = op
        .map
        .get("at")
        .and_then(sync::time_of)
        .ok_or(Rejection::Invalid)?;
    let at = clock.correct(at);
    if at > now.saturating_add(CLOCK_LEEWAY) {
        return Err(Rejection::FutureTime);
    }
    Ok(at)
}

async fn apply_op(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    op: &Op,
    at: OffsetDateTime,
) -> Result<Outcome, OpError> {
    match op.kind {
        Kind::CardCreate => sync_cards::create(state, tx, user_id, &op.map).await,
        Kind::CardEdit => sync_cards::edit(state, tx, user_id, &op.map).await,
        Kind::CardDelete => sync_cards::delete(state, tx, user_id, &op.map).await,
        Kind::GrammarAnswer => {
            let given = sync_grammar::Offline {
                op_id: op.op_id,
                map: &op.map,
                at,
            };
            sync_grammar::answer(state, tx, user_id, &given).await
        }
    }
}

async fn apply_all(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let now = state.clock.now();
    let (ops, clock) = envelope(bytes, now)?;
    // Read before any transaction: it may call `identity`.
    let tz = if ops.iter().any(|op| op.kind == Kind::GrammarAnswer) {
        profile::for_user(state, user_id, now).await.tz
    } else {
        String::new()
    };
    let mut answer = Answer::default();
    let mut reviews = BTreeSet::new();
    let mut seen = HashSet::new();
    for op in ops.iter().filter(|op| seen.insert(op.op_id)) {
        let mut tx = state.pool.begin().await?;
        let fresh = store::claim_op(&mut tx, user_id, op.op_id, now)
            .await
            .map_err(store_error)?;
        if !fresh {
            let outcome = store::outcome_of(&mut tx, user_id, op.op_id)
                .await
                .map_err(store_error)?;
            answer.take(&outcome);
            answer.duplicates.push(op.op_id);
            // In case the first call failed before the review was judged.
            if op.kind == Kind::GrammarAnswer {
                let review = store::review_of_op(&mut tx, user_id, op.op_id)
                    .await
                    .map_err(store_error)?;
                reviews.extend(review);
            }
            continue;
        }
        let online = store::answered_online(&mut tx, user_id, op.op_id)
            .await
            .map_err(store_error)?;
        if online {
            answer.duplicates.push(op.op_id);
            continue;
        }
        let applied = match time_of_op(op, clock, now) {
            Ok(at) => apply_op(state, &mut tx, user_id, op, at).await,
            Err(rejection) => Err(rejection.into()),
        };
        match applied {
            Ok(mut outcome) => {
                let review = outcome.review.take();
                let outcome = outcome.into_json(op.op_id);
                store::keep_outcome(&mut tx, user_id, op.op_id, &outcome)
                    .await
                    .map_err(store_error)?;
                tx.commit().await?;
                answer.take(&outcome);
                answer.applied.push(op.op_id);
                reviews.extend(review);
            }
            Err(OpError::Rejected(rejection)) => {
                tx.rollback().await?;
                answer
                    .rejected
                    .push(json!({"op_id": op.op_id, "code": rejection.code()}));
            }
            Err(OpError::Failed(error)) => return Err(error),
        }
    }
    // Oldest day first, as the standing moves from one review to the next.
    for review in &reviews {
        sync_grammar::judge(state, user_id, review, &tz).await?;
    }
    Ok(Reply::json(
        StatusCode::OK,
        json!({
            "applied": answer.applied,
            "duplicates": answer.duplicates,
            "conflicts": answer.conflicts,
            "rejected": answer.rejected,
            "merged": answer.merged,
        }),
    ))
}

/// `POST /api/v1/sync/changes`.
pub async fn push(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let bytes = read_body_up_to(body, MAX_BODY_BYTES).await.ok_or_else(|| {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            code::PAYLOAD_TOO_LARGE,
            "The request body is too large.",
        )
    })?;
    let named = sync::without_sent_at(&bytes);
    let call = Call {
        scope: user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &named,
    };
    idempotent::run(&state, call, || apply_all(&state, user_id, &bytes)).await
}
