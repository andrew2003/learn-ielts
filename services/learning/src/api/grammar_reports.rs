//! `POST /api/v1/grammar/exercises/{exercise_id}/report` (F08-R02): the learner says an exercise
//! is wrong. It leaves that learner's later sessions and numbers at once; enough different
//! learners with a holding reason take it out of every pool until the review. The note is
//! learner text and is never logged.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use serde_json::Value;
use uuid::Uuid;

use super::body::{parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::reply::Reply;
use crate::app::AppState;
use crate::store::grammar_reports::{self as store, HOLD_AFTER_REPORTERS, NewReport};

const REASONS: [&str; 5] = [
    "two_correct_answers",
    "wrong_answer",
    "typo",
    "unclear",
    "other",
];
const MAX_NOTE_CHARS: usize = 500;

struct Report {
    reason: &'static str,
    note: Option<String>,
}

fn request(bytes: &[u8]) -> ApiResult<Report> {
    let map = parse_object(bytes, &["reason", "note"])?;
    let reason = match map.get("reason") {
        None => return Err(refused("reason", "REQUIRED")),
        Some(Value::String(text)) => REASONS.iter().find(|known| **known == text.as_str()),
        Some(_) => None,
    }
    .ok_or_else(|| refused("reason", "INVALID"))?;
    let note = match map.get("note") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.chars().count() > MAX_NOTE_CHARS {
                return Err(refused("note", "TOO_LONG"));
            }
            if text.is_empty() {
                None
            } else {
                Some(text.to_owned())
            }
        }
        Some(_) => return Err(refused("note", "INVALID")),
    };
    Ok(Report { reason, note })
}

async fn save(
    state: &AppState,
    user_id: Uuid,
    exercise_id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let report = request(bytes)?;
    let now = now_of(state);
    let mut tx = state.pool.begin().await?;
    if !store::lock_exercise(&mut tx, exercise_id)
        .await
        .map_err(store_error)?
        || !store::served(&mut tx, user_id, exercise_id)
            .await
            .map_err(store_error)?
    {
        return Err(ApiError::not_found());
    }
    let new = NewReport {
        report_id: state.ids.next_id(),
        exercise_id,
        user_id,
        reason: report.reason,
        note: report.note.as_deref(),
    };
    store::upsert(&mut tx, &new, now).await.map_err(|error| {
        tracing::error!(error = %error, "grammar report not saved");
        ApiError::from(common::problem::Problem::internal())
    })?;
    let reporters = store::holding_reporters(&mut tx, exercise_id)
        .await
        .map_err(store_error)?;
    if reporters >= HOLD_AFTER_REPORTERS {
        store::hold(&mut tx, exercise_id)
            .await
            .map_err(store_error)?;
    }
    tx.commit().await?;
    tracing::info!(exercise_id = %exercise_id, reason = report.reason, "grammar exercise reported");
    Ok(Reply::empty(StatusCode::NO_CONTENT))
}

/// `POST /api/v1/grammar/exercises/{exercise_id}/report`.
pub async fn report(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(exercise_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let exercise_id = parse_id(&exercise_id)?;
    let bytes = read_body(body).await?;
    let action = || async { save(&state, user_id, exercise_id, &bytes).await };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_r02_a_report_has_a_known_reason_and_a_short_note() {
        assert!(request(br#"{"reason":"typo"}"#).is_ok());
        let blank = request(br#"{"reason":"typo","note":"  "}"#).unwrap();
        assert_eq!(blank.note, None);
        let long = format!(r#"{{"reason":"typo","note":"{}"}}"#, "x".repeat(501));
        let wrong = [
            r#"{"reason":"nope"}"#,
            r#"{}"#,
            r#"{"reason":"typo","extra":1}"#,
            r#"{"reason":"typo","note":5}"#,
            long.as_str(),
        ];
        for bad in wrong {
            assert_eq!(
                request(bad.as_bytes()).err().map(|e| e.status()),
                Some(422),
                "{bad}"
            );
        }
    }
}
