//! The effective answers of a version for `practice`
//! (`GET /internal/v1/versions/{version_id}/answers?user_id=`). Only a service may ask. The body
//! holds the keys of an exam, so it never goes into a log.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use uuid::Uuid;

use super::body::{parse_id, query_pairs};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use crate::app::AppState;
use crate::store::{answers, library};

const RULE: &str = "exact_case_insensitive";

fn user_id_of(uri: &Uri) -> ApiResult<Uuid> {
    let pairs = query_pairs(uri);
    let mut found = pairs.iter().filter(|(name, _)| name == "user_id");
    let value = found.next().map(|(_, value)| value.as_str());
    let invalid =
        |code: &str| ApiError::from(Problem::validation(vec![FieldError::new("user_id", code)]));
    match value {
        None => Err(invalid("REQUIRED")),
        Some(_) if found.next().is_some() => Err(invalid("INVALID")),
        Some(text) => Uuid::parse_str(text).map_err(|_| invalid("INVALID")),
    }
}

/// `GET /internal/v1/versions/{version_id}/answers`
pub async fn get_version_answers(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    Path(version_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let version_id = parse_id(&version_id)?;
    let user_id = user_id_of(&uri)?;
    if !library::version_readable(&state.pool, user_id, version_id).await? {
        return Err(ApiError::not_found());
    }
    let (found, groups) = answers::effective_answers(&state.pool, version_id, user_id).await?;
    let mut evidence = answers::version_evidence(&state.pool, version_id).await?;
    let groups: BTreeMap<Uuid, Value> = groups
        .into_iter()
        .map(|group| {
            (
                group.id,
                json!({
                    "id": group.id,
                    "questions": group.questions,
                    "accepted_set": group.accepted_set,
                    "order": group.order,
                }),
            )
        })
        .collect();
    let items: Vec<Value> = found
        .into_iter()
        .map(|answer| {
            let mut item = json!({
                "question_id": answer.question_id,
                "number": answer.number,
                "accepted": answer.accepted,
                "source": answer.source.as_str(),
                "rule": RULE,
            });
            if let (Some(found), Some(map)) =
                (evidence.remove(&answer.question_id), item.as_object_mut())
            {
                let mut value = json!({"text": found.text});
                if let (Some((start, end)), Some(fields)) = (found.times, value.as_object_mut()) {
                    fields.insert("start_ms".to_owned(), json!(start));
                    fields.insert("end_ms".to_owned(), json!(end));
                }
                map.insert("evidence".to_owned(), value);
            }
            let group = answer.group.and_then(|id| groups.get(&id));
            if let (Some(group), Some(map)) = (group, item.as_object_mut()) {
                map.insert("group".to_owned(), group.clone());
            }
            item
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"version_id": version_id, "items": items}),
    )
    .into_response())
}
