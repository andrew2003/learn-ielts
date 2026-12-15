//! The result of a submitted attempt. A reading of the stored grade: the answers, the keys and
//! the evidence never go into a log.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use common::problem::Problem;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::body::parse_id;
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::views;
use crate::app::AppState;
use crate::domain::highlights;
use crate::domain::state::State as AttemptState;
use crate::grading::{self, Outcome};
use crate::store::{annotations, attempts, grades, snapshots};

const NO_CACHE: &str = "private, no-store";

fn not_submitted(detail: &str) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "NOT_SUBMITTED",
        "The attempt is not submitted.",
    )
    .with_detail(detail)
}

fn being_prepared() -> ApiError {
    ApiError::from(
        Problem::unavailable()
            .with_detail("The result is being prepared")
            .with_retry_after(5),
    )
}

#[derive(Deserialize)]
struct StoredEvidence {
    text: String,
    #[serde(default)]
    start_ms: Option<i32>,
    #[serde(default)]
    end_ms: Option<i32>,
}

#[derive(Deserialize)]
struct StoredGroup {
    id: Uuid,
    questions: Vec<u32>,
    accepted_set: Vec<String>,
    order: String,
}

#[derive(Deserialize)]
struct StoredItem {
    question_id: Uuid,
    number: u32,
    part: u32,
    #[serde(default)]
    given: Value,
    correct: bool,
    accepted: Vec<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    evidence: Option<StoredEvidence>,
    #[serde(default)]
    group: Option<StoredGroup>,
}

impl StoredItem {
    fn to_json(&self) -> Value {
        let mut item = json!({
            "question_id": self.question_id,
            "number": self.number,
            "part": self.part,
            "given": self.given,
            "correct": self.correct,
            "accepted": self.accepted,
        });
        let Some(map) = item.as_object_mut() else {
            return item;
        };
        if let Some(reason) = &self.reason {
            map.insert("reason".to_owned(), json!(reason));
        }
        if let Some(evidence) = &self.evidence {
            let mut value = json!({"text": evidence.text});
            if let (Some(start), Some(end), Some(fields)) =
                (evidence.start_ms, evidence.end_ms, value.as_object_mut())
            {
                fields.insert("start_ms".to_owned(), json!(start));
                fields.insert("end_ms".to_owned(), json!(end));
            }
            map.insert("evidence".to_owned(), value);
        }
        if let Some(group) = &self.group {
            map.insert(
                "group".to_owned(),
                json!({
                    "id": group.id,
                    "questions": group.questions,
                    "accepted_set": group.accepted_set,
                    "order": group.order,
                }),
            );
        }
        item
    }
}

async fn result(state: &AppState, user_id: Uuid, id: Uuid) -> ApiResult<Response> {
    let row = {
        let mut conn = state.pool.acquire().await?;
        attempts::get_owned(&mut conn, user_id, id)
            .await?
            .ok_or_else(ApiError::not_found)?
    };
    match row.state() {
        AttemptState::Created
        | AttemptState::SoundCheck
        | AttemptState::Listening
        | AttemptState::Review2Min
        | AttemptState::Interrupted
        | AttemptState::Practicing => {
            return Err(not_submitted("Submit the attempt first."));
        }
        AttemptState::Expired if row.started_at.is_none() => {
            return Err(not_submitted("This attempt has no result"));
        }
        AttemptState::Submitted | AttemptState::Expired => {
            match grading::ensure_graded(state, id).await {
                Ok(Outcome::Graded) => {}
                Ok(Outcome::Waiting) => return Err(being_prepared()),
                Ok(Outcome::NotApplicable) => {
                    return Err(not_submitted("This attempt has no result"));
                }
                Err(error) => {
                    tracing::error!(error = ?error, "grading for the result failed");
                    return Err(ApiError::from(Problem::internal()));
                }
            }
        }
        AttemptState::Graded => {}
    }
    let mut conn = state.pool.acquire().await?;
    let grade = grades::latest(&mut conn, id)
        .await?
        .ok_or_else(being_prepared)?;
    let snapshot = snapshots::get(&mut conn, id).await?;
    let (notes, _) = annotations::get(&mut conn, id).await?;
    let mut questions = Vec::new();
    if let Value::Array(items) = &grade.items.0 {
        for item in items {
            match serde_json::from_value::<StoredItem>(item.clone()) {
                Ok(read) => questions.push(read.to_json()),
                Err(_) => tracing::error!("a stored grade item has an unknown shape"),
            }
        }
    }
    let mut body = json!({
        "attempt_id": id,
        "state": "graded",
        "raw": grade.raw,
        "max": grade.max,
        "flags": grade.flags,
        "grade_version": grade.grade_version,
        "questions": questions,
    });
    if let Some(map) = body.as_object_mut() {
        if let Some(band) = grade.band {
            map.insert("band".to_owned(), json!(band));
            map.insert("band_estimate".to_owned(), json!(true));
            if let Some(version) = grade.band_table_version {
                map.insert("band_table_version".to_owned(), json!(version));
            }
        }
        if let Some(note) = &grade.band_note {
            map.insert("band_note".to_owned(), json!(note));
        }
        if let Some(correction_id) = grade.correction_id {
            let before =
                grades::version(&mut conn, id, Some(grade.grade_version.saturating_sub(1))).await?;
            if let Some(before) = before {
                let mut previous = json!({
                    "grade_version": before.grade_version,
                    "raw": before.raw,
                    "max": before.max,
                });
                if let (Some(band), Some(fields)) = (before.band, previous.as_object_mut()) {
                    fields.insert("band".to_owned(), json!(band));
                }
                map.insert(
                    "regrade".to_owned(),
                    json!({
                        "correction_id": correction_id,
                        "regraded_at": views::timestamp(grade.created_at),
                        "previous": previous,
                    }),
                );
            }
        }
        let words = snapshot
            .map(|snapshot| highlights::words(&snapshot, &notes))
            .unwrap_or_default();
        if !words.is_empty() {
            map.insert("highlighted_words".to_owned(), json!(words));
        }
    }
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `GET /api/v1/attempts/{attempt_id}/result`
pub async fn get_attempt_result(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let mut response = match result(&state, caller.user_id, id).await {
        Ok(response) => response,
        Err(error) => error.into_response(),
    };
    if response.status() == StatusCode::OK || response.status() == StatusCode::CONFLICT {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
    }
    Ok(response)
}
