//! The clock calls: events of the exam flow, the heartbeat and leave.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::body::{SMALL_BODY_BYTES, field_error, lease_token, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::gate::{self, Tx};
use super::idempotent::Reply;
use super::views;
use crate::app::AppState;
use crate::domain::rules::REVIEW_MS;
use crate::domain::state::{Event, State as AttemptState};
use crate::store::attempts::{self, ApplyError, AttemptRow, apply_event};
use crate::store::{clock, reveals, snapshots};

const EVENT_TYPES: [&str; 6] = [
    "sound_check_passed",
    "audio_ready",
    "exam_started",
    "audio_ended",
    "tab_hidden",
    "tab_visible",
];

/// Total play time of the exam audio, in milliseconds.
async fn audio_total_ms(tx: &mut Tx, attempt_id: Uuid) -> ApiResult<i64> {
    let snapshot = snapshots::get(tx, attempt_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(snapshot
        .audio
        .iter()
        .map(|audio| i64::from(audio.duration_ms))
        .sum())
}

struct EventRequest {
    token: String,
    kind: String,
    client_ts: OffsetDateTime,
    seq: i32,
}

fn parse_event(map: &Map<String, Value>) -> ApiResult<EventRequest> {
    let token = lease_token(map)?.to_owned();
    let kind = match map.get("type") {
        None => return Err(field_error("type", "REQUIRED")),
        Some(Value::String(text)) if EVENT_TYPES.contains(&text.as_str()) => text.clone(),
        Some(_) => return Err(field_error("type", "INVALID")),
    };
    let client_ts = match map.get("client_ts") {
        None => return Err(field_error("client_ts", "REQUIRED")),
        Some(found) => found
            .as_str()
            .and_then(|text| OffsetDateTime::parse(text, &Rfc3339).ok())
            .ok_or_else(|| field_error("client_ts", "INVALID"))?,
    };
    let seq = match map.get("seq") {
        None => return Err(field_error("seq", "REQUIRED")),
        Some(found) => found
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .filter(|number| *number >= 1)
            .ok_or_else(|| field_error("seq", "INVALID"))?,
    };
    Ok(EventRequest {
        token,
        kind,
        client_ts,
        seq,
    })
}

fn invalid_transition(kind: &str, state: AttemptState) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "INVALID_TRANSITION",
        "That step is not allowed now.",
    )
    .with_detail(&format!("{kind} is not allowed from {state}."))
}

fn seq_conflict(seq: i32) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "EVENT_SEQ_CONFLICT",
        "Event sequence conflict.",
    )
    .with_detail(&format!("Sequence {seq} was used for another type."))
}

/// The attempt after the step. The caller commits.
async fn step(
    tx: &mut Tx,
    row: &AttemptRow,
    request: &EventRequest,
    now: OffsetDateTime,
) -> ApiResult<()> {
    let applied = match request.kind.as_str() {
        "sound_check_passed" => apply_event(tx, row.id, Event::SoundCheckPassed, now).await,
        "audio_ready" => apply_event(tx, row.id, Event::AudioReady, now).await,
        "exam_started" => apply_event(tx, row.id, Event::ExamStarted, now).await,
        "audio_ended" => apply_event(tx, row.id, Event::AudioEnded, now).await,
        "tab_hidden" => {
            clock::set_tab_hidden(tx, row.id, Some(now)).await?;
            return Ok(());
        }
        _ => {
            clock::set_tab_hidden(tx, row.id, None).await?;
            return Ok(());
        }
    };
    match applied {
        Ok(_) => {}
        Err(ApplyError::Invalid(_)) => return Err(invalid_transition(&request.kind, row.state())),
        Err(ApplyError::NotFound) => return Err(ApiError::not_found()),
        Err(ApplyError::Db(error)) => return Err(error.into()),
    }
    match request.kind.as_str() {
        "exam_started" => {
            let total = audio_total_ms(tx, row.id).await?;
            clock::set_initial_deadline(tx, row.id, now, total, i64::from(REVIEW_MS)).await?;
        }
        "audio_ended" => clock::shorten_to_review(tx, row, now, i64::from(REVIEW_MS)).await?,
        _ => {}
    }
    Ok(())
}

/// `POST /api/v1/attempts/{attempt_id}/events`
pub async fn post_event(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let map = parse_object(&bytes, &["lease_token", "type", "client_ts", "seq"])?;
    let request = parse_event(&map)?;
    let now = state.clock.now();
    let (mut tx, row) = gate::with_lease(&state, caller.user_id, id, &request.token, now).await?;
    if row.mode == "practice" {
        if !matches!(request.kind.as_str(), "tab_hidden" | "tab_visible") {
            return gate::refuse(tx, invalid_transition(&request.kind, row.state())).await;
        }
        let revealed = reveals::of_row(&mut tx, &row).await?;
        tx.commit().await?;
        return Ok(
            Reply::json(StatusCode::OK, views::status(&row, now, &revealed)).into_response(),
        );
    }
    let known: Option<String> =
        sqlx::query_scalar("SELECT type FROM attempt_events WHERE attempt_id = $1 AND seq = $2")
            .bind(id)
            .bind(request.seq)
            .fetch_optional(&mut *tx)
            .await?;
    match known {
        Some(kind) if kind != request.kind => {
            return gate::refuse(tx, seq_conflict(request.seq)).await;
        }
        Some(_) => {}
        None => {
            if let Err(error) = step(&mut tx, &row, &request, now).await {
                return gate::refuse(tx, error).await;
            }
            sqlx::query(
                "INSERT INTO attempt_events (attempt_id, seq, type, client_ts, received_at) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(id)
            .bind(request.seq)
            .bind(&request.kind)
            .bind(request.client_ts)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
    }
    let row = attempts::get_owned(&mut tx, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let revealed = reveals::of_row(&mut tx, &row).await?;
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, views::status(&row, now, &revealed)).into_response())
}

/// `POST /api/v1/attempts/{attempt_id}/heartbeat`
pub async fn heartbeat(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let map = parse_object(&bytes, &["lease_token", "audio_pos_ms"])?;
    let token = lease_token(&map)?.to_owned();
    let position = match map.get("audio_pos_ms") {
        None => None,
        Some(found) => Some(
            found
                .as_i64()
                .and_then(|number| i32::try_from(number).ok())
                .filter(|number| *number >= 0)
                .ok_or_else(|| field_error("audio_pos_ms", "INVALID"))?,
        ),
    };
    let now = state.clock.now();
    let (mut tx, mut row) = gate::with_lease(&state, caller.user_id, id, &token, now).await?;
    if let Some(position) = position {
        let total = audio_total_ms(&mut tx, id).await?;
        let clamped = i64::from(position).min(total);
        clock::set_audio_pos(&mut tx, id, i32::try_from(clamped).unwrap_or(0)).await?;
        row.audio_pos_ms = i32::try_from(clamped).ok();
    }
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, views::heartbeat(&row, now)).into_response())
}

/// `POST /api/v1/attempts/{attempt_id}/leave`. No `Idempotency-Key` is needed: a closing tab
/// sends it with `sendBeacon`, which cannot set headers.
pub async fn leave(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let map = parse_object(&bytes, &["lease_token"])?;
    let token = lease_token(&map)?.to_owned();
    let now = state.clock.now();
    let (mut tx, row, hash) = gate::locked(&state, caller.user_id, id, now).await?;
    if row.state().is_submitted() {
        tx.commit().await?;
        return Ok(Reply::empty(StatusCode::NO_CONTENT).into_response());
    }
    if !crate::domain::lease::matches(&token, &hash) {
        return gate::refuse(tx, super::error::problems::lease_lost()).await;
    }
    clock::alive(&mut tx, row, now).await?;
    clock::leave(&mut tx, id, now).await?;
    tx.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT).into_response())
}
