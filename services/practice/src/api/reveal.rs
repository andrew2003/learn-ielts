//! `reveal`: tell correct or wrong, and nothing else, for questions of an open practice attempt.
//! A question that was told is frozen. The keys come from `content` with no transaction open;
//! what is told is computed from the answers read under the row lock, so an answer saved just
//! before is the one that counts.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::problem::Problem;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::body::{SMALL_BODY_BYTES, field_error, lease_token, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::gate;
use super::idempotent::{self, Call, Reply};
use crate::app::AppState;
use crate::domain::lease;
use crate::domain::practice::{self, Scope};
use crate::domain::state::State as AttemptState;
use crate::grading::{self, compute};
use crate::store::reveals::{self, Revealed};
use crate::store::{clock, save, snapshots};

fn parse_scope(map: &Map<String, Value>) -> ApiResult<Scope> {
    let Some(Value::Object(scope)) = map.get("scope") else {
        let code = if map.contains_key("scope") {
            "INVALID"
        } else {
            "REQUIRED"
        };
        return Err(field_error("scope", code));
    };
    let number_of = |name: &str| -> ApiResult<u32> {
        scope
            .get(name)
            .and_then(Value::as_u64)
            .filter(|number| *number >= 1)
            .and_then(|number| u32::try_from(number).ok())
            .ok_or_else(|| field_error(&format!("scope.{name}"), "INVALID"))
    };
    let known: &[&str] = match scope.get("type").and_then(Value::as_str) {
        Some("question") => &["type", "number"],
        Some("group") => &["type", "position"],
        Some("all") => &["type"],
        _ => return Err(field_error("scope.type", "INVALID")),
    };
    if let Some(extra) = scope.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(field_error(&format!("scope.{extra}"), "UNKNOWN_FIELD"));
    }
    Ok(match scope.get("type").and_then(Value::as_str) {
        Some("question") => Scope::Question(number_of("number")?),
        Some("group") => Scope::Group(number_of("position")?),
        _ => Scope::All,
    })
}

fn keys_unavailable() -> ApiError {
    ApiError::from(
        Problem::unavailable()
            .with_detail("The answers cannot be checked now.")
            .with_retry_after(5),
    )
}

/// `POST /api/v1/attempts/{attempt_id}/reveal`
pub async fn reveal_answers(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let path = format!("/api/v1/attempts/{id}/reveal");
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: &path,
        headers: &headers,
        body: &bytes,
        replay_created_as_ok: false,
    };
    idempotent::run(&state, call, || reveal(&state, caller.user_id, id, &bytes)).await
}

async fn reveal(state: &AppState, user_id: Uuid, id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let map = parse_object(bytes, &["lease_token", "scope"])?;
    let token = lease_token(&map)?.to_owned();
    let scope = parse_scope(&map)?;
    let now = state.clock.now();

    let (mut tx, row, hash) = gate::locked(state, user_id, id, now).await?;
    if row.mode != "practice" {
        return gate::refuse(tx, problems::not_in_exam()).await;
    }
    if row.state() != AttemptState::Practicing {
        return gate::refuse(tx, problems::already_submitted()).await;
    }
    if !lease::matches(&token, &hash) {
        return gate::refuse(tx, problems::lease_lost()).await;
    }
    clock::alive(&mut tx, row.clone(), now).await?;
    let snapshot = snapshots::get(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let Some(asked) = practice::scope_questions(&snapshot, scope) else {
        return gate::refuse(tx, problems::unknown_scope()).await;
    };
    let wanted: Vec<(Uuid, u32)> = asked
        .iter()
        .map(|question| (question.id, question.number))
        .collect();
    tx.commit().await?;

    let Some(answers) = grading::answers_of(state, &row).await else {
        return Err(keys_unavailable());
    };

    let now = state.clock.now();
    let (mut tx, row, hash) = gate::locked(state, user_id, id, now).await?;
    if row.state() != AttemptState::Practicing {
        return gate::refuse(tx, problems::already_submitted()).await;
    }
    if !lease::matches(&token, &hash) {
        return gate::refuse(tx, problems::lease_lost()).await;
    }
    clock::alive(&mut tx, row, now).await?;
    let responses: BTreeMap<Uuid, Value> = save::all_current(&mut tx, id)
        .await?
        .into_iter()
        .map(|found| (found.question_id, found.value))
        .collect();
    let computed = compute::compute(&snapshot, &answers, &responses);
    if let Some(items) = computed.items.as_array() {
        for (question_id, _) in &wanted {
            let answered = responses.get(question_id).is_some_and(practice::has_answer);
            let item = items.iter().find(|item| {
                item.get("question_id").and_then(Value::as_str)
                    == Some(question_id.to_string().as_str())
            });
            let Some(item) = item.filter(|item| answered && practice::is_scored(item)) else {
                continue;
            };
            let correct = item
                .get("correct")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            reveals::insert(&mut tx, id, *question_id, correct, now).await?;
        }
    }
    let stored = reveals::all(&mut tx, id).await?;
    tx.commit().await?;

    let told: Vec<Value> = wanted
        .iter()
        .map(|(question_id, number)| {
            stored
                .iter()
                .find(|item| item.question_id == *question_id)
                .copied()
                .unwrap_or(Revealed {
                    question_id: *question_id,
                    number: *number,
                    answered: false,
                    correct: None,
                })
                .to_value()
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        serde_json::json!({"revealed": told}),
    ))
}
