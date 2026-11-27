//! Submit: the first call with the lease wins and closes the attempt; a repeat answers the same.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use common::problem::Problem;
use serde_json::{Value, json};
use uuid::Uuid;

use super::body::{OPS_BODY_BYTES, field_error, lease_token, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::gate;
use super::idempotent::Reply;
use super::responses::question_types;
use super::views::timestamp;
use crate::app::AppState;
use crate::domain::clock::client_timeout_is_believed;
use crate::domain::lease;
use crate::domain::ops::{self, MAX_OPS_SAVE, Op};
use crate::domain::state::{Event, SubmitReason};
use crate::grading;
use crate::store::attempts::{self, ApplyError, AttemptRow, apply_event};
use crate::store::clock::{self, FLAG_TIMED_OUT};
use crate::store::{events, save};

fn not_started() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "INVALID_TRANSITION",
        "Invalid transition.",
    )
    .with_detail("The exam has not started.")
}

fn section_locked() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "SECTION_LOCKED", "Section locked.")
        .with_detail("Time is up; the attempt was closed by the server.")
}

fn body_of(row: &AttemptRow) -> Option<Value> {
    Some(json!({
        "attempt_id": row.id,
        "state": row.state,
        "submitted_at": timestamp(row.submitted_at?),
        "reason": row.submit_reason.as_deref().unwrap_or("user"),
    }))
}

/// `final_ops` may be missing or empty.
fn final_ops(value: Option<&Value>) -> ApiResult<Vec<Op>> {
    match value {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) if items.is_empty() => Ok(Vec::new()),
        found => ops::parse_ops("final_ops", found, MAX_OPS_SAVE)
            .map_err(|errors| ApiError::from(Problem::validation(errors))),
    }
}

/// Grades after the submit is stored. A failure here never undoes the submit: the sweeper
/// tries again.
async fn grade_now(state: &AppState, id: Uuid) {
    if let Err(error) = grading::ensure_graded(state, id).await {
        tracing::error!(error = ?error, "grading after a submit failed");
    }
}

async fn answer(state: &AppState, user_id: Uuid, id: Uuid) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let row = attempts::get_owned(&mut conn, user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let body = body_of(&row).ok_or_else(not_started)?;
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `POST /api/v1/attempts/{attempt_id}/submit`
pub async fn submit_attempt(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, OPS_BODY_BYTES).await?;
    let map = parse_object(&bytes, &["lease_token", "reason", "final_ops"])?;
    let token = lease_token(&map)?.to_owned();
    let asked = match map.get("reason").and_then(Value::as_str) {
        Some("user") => SubmitReason::User,
        Some("timeout") => SubmitReason::Timeout,
        Some(_) => return Err(field_error("reason", "INVALID")),
        None => {
            let code = if map.contains_key("reason") {
                "INVALID"
            } else {
                "REQUIRED"
            };
            return Err(field_error("reason", code));
        }
    };
    let ops = final_ops(map.get("final_ops"))?;
    let now = state.clock.now();
    let (mut tx, row, hash) = gate::locked(&state, caller.user_id, id, now).await?;

    if row.state().is_submitted() {
        let by_server: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM attempt_transitions WHERE attempt_id = $1 \
             AND event = 'expire')",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if asked == SubmitReason::User && by_server && row.submitted_at.is_some() {
            return gate::refuse(tx, section_locked()).await;
        }
        save::store_aside(&mut tx, id, &ops, now).await?;
        tx.commit().await?;
        grade_now(&state, id).await;
        return answer(&state, caller.user_id, id).await;
    }
    if !lease::matches(&token, &hash) {
        return gate::refuse(tx, problems::lease_lost()).await;
    }
    if row.started_at.is_none() {
        return gate::refuse(tx, not_started()).await;
    }
    let row = clock::alive(&mut tx, row, now).await?;
    if !ops.is_empty() {
        let types = question_types(&mut tx, id).await?;
        save::apply_ops(&mut tx, id, &types, &ops, now).await?;
    }
    let reason = match (asked, row.deadline_at) {
        (SubmitReason::Timeout, Some(deadline)) if client_timeout_is_believed(deadline, now) => {
            SubmitReason::Timeout
        }
        _ => SubmitReason::User,
    };
    match apply_event(&mut tx, id, Event::Submit(reason), now).await {
        Ok(_) => {}
        Err(ApplyError::Invalid(_)) => return gate::refuse(tx, not_started()).await,
        Err(ApplyError::NotFound) => return Err(ApiError::not_found()),
        Err(ApplyError::Db(error)) => return Err(error.into()),
    }
    if reason == SubmitReason::Timeout {
        clock::add_flags(&mut tx, id, &[FLAG_TIMED_OUT]).await?;
    }
    sqlx::query("UPDATE attempts SET left_at = NULL, grade_retry_at = NULL WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let closed = attempts::get_owned(&mut tx, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    events::submitted(&mut tx, &state.outbox, &closed).await?;
    tx.commit().await?;
    grade_now(&state, id).await;
    answer(&state, caller.user_id, id).await
}
