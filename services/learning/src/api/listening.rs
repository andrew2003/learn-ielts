//! The Listening level and the suggested AI lessons (F10-R01, F03-R04). Nothing here reads an
//! answer or a transcript, and the logs carry ids and counts only.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use time::format_description::well_known::Rfc3339;

use super::body::{parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::errors::store_error;
use super::guided::open_part_of;
use super::reply::{Reply, require_key};
use crate::app::AppState;
use crate::level::{self, Answer, DEFAULT_LEVEL};
use crate::store::listening::{self, StoredLevel};
use crate::suggest::{self, SuggestError};

const RETRY_AFTER_SECONDS: u64 = 5;
const DEFAULT_LIMIT: u32 = 3;
const MAX_LIMIT: u32 = 10;

fn level_json(stored: Option<&StoredLevel>, open_part: i32) -> Value {
    match stored {
        Some(stored) => json!({
            "level": stored.level,
            "open_part": open_part,
            "reason": stored.reason,
            "placed_at": stored.placed_at.format(&Rfc3339).unwrap_or_default(),
        }),
        None => json!({
            "level": DEFAULT_LEVEL,
            "open_part": open_part,
            "reason": "DEFAULT_LEVEL",
            "placed_at": Value::Null,
        }),
    }
}

pub async fn get_level(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let open_part = open_part_of(&state, caller.user_id).await?;
    let mut conn = state.pool.acquire().await?;
    let stored = listening::level_of(&mut conn, caller.user_id)
        .await
        .map_err(store_error)?;
    Ok(Reply::json(StatusCode::OK, level_json(stored.as_ref(), open_part)).into_response())
}

enum Placement {
    Skip,
    Answers(Vec<Answer>),
}

fn invalid(field: &str) -> FieldError {
    FieldError::new(field, "INVALID")
}

fn parse_answers(items: &[Value]) -> Result<Vec<Answer>, Vec<FieldError>> {
    let mut errors = Vec::new();
    let mut by_step: [Option<Answer>; 3] = [None; 3];
    if items.len() != 3 {
        errors.push(invalid("answers"));
    }
    for (index, item) in items.iter().enumerate() {
        let name = format!("answers[{index}]");
        let Some(map) = item.as_object() else {
            errors.push(invalid(&name));
            continue;
        };
        for key in map.keys().filter(|key| *key != "step" && *key != "result") {
            errors.push(FieldError::new(&format!("{name}.{key}"), "UNKNOWN_FIELD"));
        }
        let step = map
            .get("step")
            .and_then(Value::as_i64)
            .filter(|step| (1..=3).contains(step))
            .and_then(|step| usize::try_from(step - 1).ok());
        let result = map
            .get("result")
            .and_then(Value::as_str)
            .and_then(Answer::parse);
        match (step, result) {
            (Some(step), Some(result)) => match by_step.get_mut(step) {
                Some(slot) if slot.is_none() => *slot = Some(result),
                _ => errors.push(invalid(&format!("{name}.step"))),
            },
            (step, result) => {
                if step.is_none() {
                    errors.push(invalid(&format!("{name}.step")));
                }
                if result.is_none() {
                    errors.push(invalid(&format!("{name}.result")));
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let answers: Vec<Answer> = by_step.iter().flatten().copied().collect();
    if answers.len() == 3 {
        Ok(answers)
    } else {
        Err(vec![invalid("answers")])
    }
}

fn parse_placement(map: &Map<String, Value>) -> Result<Placement, Vec<FieldError>> {
    match (map.get("skip"), map.get("answers")) {
        (Some(_), Some(_)) => Err(vec![invalid("skip"), invalid("answers")]),
        (Some(Value::Bool(true)), None) => Ok(Placement::Skip),
        (Some(_), None) => Err(vec![invalid("skip")]),
        (None, Some(Value::Array(items))) => parse_answers(items).map(Placement::Answers),
        (None, Some(_)) => Err(vec![invalid("answers")]),
        (None, None) => Err(vec![FieldError::new("skip", "REQUIRED")]),
    }
}

pub async fn place_level(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let bytes = read_body(request_body).await?;
    let map = parse_object(&bytes, &["skip", "answers"])?;
    let placement =
        parse_placement(&map).map_err(|errors| ApiError::from(Problem::validation(errors)))?;
    let (level, reason) = match placement {
        Placement::Skip => (DEFAULT_LEVEL, "SKIPPED"),
        Placement::Answers(answers) => (level::from_answers(&answers), "PLACED"),
    };
    let open_part = open_part_of(&state, caller.user_id).await?;
    let mut conn = state.pool.acquire().await?;
    let stored = listening::place(&mut conn, caller.user_id, level, reason, state.clock.now())
        .await
        .map_err(store_error)?;
    Ok(Reply::json(StatusCode::OK, level_json(Some(&stored), open_part)).into_response())
}

fn parse_limit(uri: &Uri) -> ApiResult<u32> {
    let mut limit = DEFAULT_LIMIT;
    for (name, value) in query_pairs(uri) {
        if name == "limit" {
            limit = value
                .parse::<u32>()
                .ok()
                .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                .ok_or_else(|| {
                    ApiError::from(Problem::validation(vec![FieldError::new(
                        "limit", "INVALID",
                    )]))
                })?;
        }
    }
    Ok(limit)
}

pub async fn get_suggested(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let limit = parse_limit(&uri)?;
    let suggested = suggest::suggest(&state, caller.user_id, limit)
        .await
        .map_err(|error| match error {
            SuggestError::ContentDown => problems::try_again(RETRY_AFTER_SECONDS),
            other => {
                tracing::error!(error = %other, "cannot suggest lessons");
                ApiError::from(Problem::internal())
            }
        })?;
    let items: Vec<Value> = suggested
        .items
        .iter()
        .map(|lesson| {
            json!({
                "test_id": lesson.test_id,
                "section_id": lesson.section_id,
                "version_id": lesson.version_id,
                "title": lesson.title,
                "source": "ai_made",
                "level": lesson.level,
                "topic": lesson.topic,
                "accent": lesson.accent,
                "audio": lesson.audio.as_str(),
                "created_at": lesson.created_at.format(&Rfc3339).unwrap_or_default(),
            })
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"level": suggested.level, "items": items, "composing": suggested.composing}),
    )
    .into_response())
}
