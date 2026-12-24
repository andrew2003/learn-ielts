//! `createContentReport`: a signed-in person reports a fault of a shared test (F14-R01).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{Call, Reply, run};
use crate::app::AppState;
use crate::domain::review::{
    MAX_DETAIL_CHARS, MAX_SUGGESTION_CHARS, MAX_SUGGESTIONS, ReportReason, TargetType,
};
use crate::store::Ctx;
use crate::store::reports::{self, NewReport, ReportError, Reported};

impl From<ReportError> for ApiError {
    fn from(error: ReportError) -> Self {
        match error {
            ReportError::NotFound => Self::not_found(),
            ReportError::NotShared => Self::new(
                StatusCode::CONFLICT,
                "NOT_SHARED",
                "This test is not shared.",
            ),
            ReportError::LimitReached { retry_after_secs } => Self::from(
                Problem::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    code::RATE_LIMITED,
                    "Too many reports.",
                )
                .with_retry_after(retry_after_secs),
            ),
            ReportError::Database(error) => Self::from(error),
        }
    }
}

/// Free text of a person, trimmed. `None` when it cannot be stored.
pub(super) fn clean_text(value: &Value, max_chars: usize) -> Option<String> {
    let text = value.as_str()?;
    (!text.contains('\0') && text.chars().count() <= max_chars).then(|| text.trim().to_owned())
}

fn parse_target(value: Option<&Value>, reader: &mut FieldReader) -> Option<(TargetType, Uuid)> {
    let Some(value) = value else {
        reader.extend(vec![FieldError::new("target", "REQUIRED")]);
        return None;
    };
    let Value::Object(map) = value else {
        reader.invalid("target");
        return None;
    };
    let unknown = map
        .keys()
        .filter(|key| !["type", "id"].contains(&key.as_str()))
        .map(|key| FieldError::new(&format!("target.{key}"), "UNKNOWN_FIELD"))
        .collect();
    reader.extend(unknown);
    let target_type = map
        .get("type")
        .and_then(Value::as_str)
        .and_then(TargetType::parse);
    if target_type.is_none() {
        reader.invalid("target.type");
    }
    let id = map
        .get("id")
        .and_then(Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok());
    if id.is_none() {
        reader.invalid("target.id");
    }
    Some((target_type?, id?))
}

fn parse_suggestions(
    map: &Map<String, Value>,
    reason: Option<ReportReason>,
    reader: &mut FieldReader,
) -> Option<Vec<String>> {
    let value = map.get("suggested_accepted")?;
    let list = value
        .as_array()
        .filter(|list| (1..=MAX_SUGGESTIONS).contains(&list.len()))
        .filter(|_| reason == Some(ReportReason::WrongAnswer))
        .and_then(|list| {
            list.iter()
                .map(|item| clean_text(item, MAX_SUGGESTION_CHARS).filter(|text| !text.is_empty()))
                .collect::<Option<Vec<String>>>()
        });
    if list.is_none() {
        reader.invalid("suggested_accepted");
    }
    list
}

fn parse_report(bytes: &[u8]) -> ApiResult<NewReport> {
    let map = parse_object(bytes, &["target", "reason", "detail", "suggested_accepted"])?;
    let mut reader = FieldReader::new();
    let target = parse_target(map.get("target"), &mut reader);
    let reason_text = reader.string(&map, "reason");
    let reason = reason_text.and_then(ReportReason::parse);
    if reason_text.is_some() && reason.is_none() {
        reader.invalid("reason");
    }
    let detail = map.get("detail").and_then(|value| {
        let text = clean_text(value, MAX_DETAIL_CHARS);
        if text.is_none() {
            reader.invalid("detail");
        }
        text.filter(|text| !text.is_empty())
    });
    let suggested_accepted = parse_suggestions(&map, reason, &mut reader);
    reader.finish()?;
    match (target, reason) {
        (Some((target_type, target_id)), Some(reason)) => Ok(NewReport {
            target_type,
            target_id,
            reason,
            detail,
            suggested_accepted,
        }),
        _ => Err(ApiError::from(Problem::bad_request(
            "The body is not valid.",
        ))),
    }
}

/// `POST /api/v1/content-reports`
pub async fn create_content_report(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let reporter = caller.user_id;
    let call = Call {
        scope: reporter,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let report = parse_report(&bytes)?;
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let (status, report_id) = match reports::create(&state.pool, ctx, reporter, &report).await?
        {
            Reported::Created(id) => (StatusCode::CREATED, id),
            Reported::Existing(id) => (StatusCode::OK, id),
        };
        Ok(Reply::json(status, json!({"report_id": report_id})))
    })
    .await
}
