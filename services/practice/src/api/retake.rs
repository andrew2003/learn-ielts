//! `retake`: a new practice attempt from a graded one, of everything or of the wrong questions.
//! It is built from the stored snapshot of the source (same version, same question ids); content
//! is only asked whether the test is still there.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use uuid::Uuid;

use super::attempts::{
    PracticeStart, content_error, device_name_of, insert_practice, nested, reveal_of, timer_of,
};
use super::body::{SMALL_BODY_BYTES, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{self, Call, Reply};
use crate::app::AppState;
use crate::content::ContentError;
use crate::domain::practice::{self, FLAG_GROUP_SELECTION, FLAG_RETAKE, Options, Reveal};
use crate::domain::state::State as AttemptState;
use crate::store::{attempts, grades, snapshots};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    All,
    Wrong,
}

struct RetakeRequest {
    which: Which,
    device_name: String,
    options: Options,
}

fn parse_retake(bytes: &[u8]) -> ApiResult<RetakeRequest> {
    let map = parse_object(bytes, &["scope", "options"])?;
    let mut errors: Vec<FieldError> = Vec::new();
    let which = match map.get("scope").and_then(Value::as_str) {
        Some("all") => Some(Which::All),
        Some("wrong") => Some(Which::Wrong),
        _ => {
            let code = if map.contains_key("scope") {
                "INVALID"
            } else {
                "REQUIRED"
            };
            errors.push(FieldError::new("scope", code));
            None
        }
    };
    let mut device_name = None;
    let mut options = Options {
        reveal: Reveal::AfterGroup,
        timer_ms: None,
    };
    if let Some(found) = nested(
        &map,
        "options",
        &["device_name", "timer_ms", "reveal"],
        &mut errors,
    ) {
        device_name = device_name_of(found.get("device_name"), "options.device_name", &mut errors);
        if let Some(raw) = found.get("timer_ms") {
            options.timer_ms = timer_of(raw, &mut errors);
        }
        if let Some(raw) = found.get("reveal")
            && let Some(reveal) = reveal_of(raw, "options.reveal", &mut errors)
        {
            options.reveal = reveal;
        }
    }
    match (which, device_name) {
        (Some(which), Some(device_name)) if errors.is_empty() => Ok(RetakeRequest {
            which,
            device_name,
            options,
        }),
        _ => Err(ApiError::from(Problem::validation(errors))),
    }
}

/// `POST /api/v1/attempts/{attempt_id}/retake`
pub async fn retake_attempt(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let path = format!("/api/v1/attempts/{id}/retake");
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: &path,
        headers: &headers,
        body: &bytes,
        replay_created_as_ok: true,
    };
    idempotent::run(&state, call, || retake(&state, caller.user_id, id, &bytes)).await
}

async fn retake(state: &AppState, user_id: Uuid, id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let request = parse_retake(bytes)?;
    let (row, snapshot, items) = {
        let mut conn = state.pool.acquire().await?;
        let row = attempts::get_owned(&mut conn, user_id, id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        if row.state() != AttemptState::Graded {
            return Err(problems::not_graded());
        }
        let snapshot = snapshots::get(&mut conn, id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        let grade = grades::latest(&mut conn, id)
            .await?
            .ok_or_else(problems::not_graded)?;
        (row, snapshot, grade.items.0)
    };
    match state.content.snapshot(user_id, row.section_id).await {
        Err(
            error @ (ContentError::NotFound | ContentError::Withdrawn | ContentError::Unavailable),
        ) => {
            return Err(content_error(error));
        }
        Ok(_) | Err(ContentError::NotAllowed(_)) => {}
    }
    let start = match request.which {
        Which::All => {
            let grouped = row
                .selection
                .as_ref()
                .and_then(|selection| selection.0.get("type"))
                .and_then(Value::as_str)
                == Some("question_groups");
            let mut flags = vec![FLAG_RETAKE.to_owned()];
            if grouped {
                flags.push(FLAG_GROUP_SELECTION.to_owned());
            }
            PracticeStart {
                snapshot,
                selection: row.selection.map(|selection| selection.0),
                options: request.options,
                retake_of: Some(id),
                flags,
            }
        }
        Which::Wrong => {
            let wrong = practice::wrong_numbers(&items);
            let (reduced, numbers) = practice::retake_wrong(&snapshot, &wrong)
                .ok_or_else(problems::nothing_to_retake)?;
            PracticeStart {
                snapshot: reduced,
                selection: Some(json!({"type": "retake_wrong", "numbers": numbers})),
                options: request.options,
                retake_of: Some(id),
                flags: vec![FLAG_RETAKE.to_owned()],
            }
        }
    };
    insert_practice(state, user_id, request.device_name, start).await
}
