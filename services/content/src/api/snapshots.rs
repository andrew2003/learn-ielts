//! The snapshot of a section for `practice` (`POST /internal/v1/snapshots`). It is the exam-safe
//! copy of the newest complete version: no answer, accepted set, evidence, transcript, word,
//! flag or key.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use common::problem::FieldError;
use serde_json::Value;
use uuid::Uuid;

use super::body::{parse_object, read_body};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use crate::app::AppState;
use crate::domain::library::reasons;
use crate::domain::snapshot::{self, Ids};
use crate::store::labels;
use crate::store::library::{self, LibraryError};
use crate::store::snapshots;
use crate::store::tree::{StateFilter, load_latest_section};

fn uuid_field(map: &serde_json::Map<String, Value>, name: &str) -> Result<Uuid, FieldError> {
    match map.get(name) {
        None => Err(FieldError::new(name, "REQUIRED")),
        Some(found) => found
            .as_str()
            .and_then(|text| Uuid::parse_str(text).ok())
            .ok_or_else(|| FieldError::new(name, "INVALID")),
    }
}

/// `POST /internal/v1/snapshots`. The call only reads; an `Idempotency-Key` is accepted and
/// ignored.
pub async fn create_snapshot(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    request_body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(request_body).await?;
    let map = parse_object(&bytes, &["section_id", "user_id"])?;
    let (section_id, user_id) = match (uuid_field(&map, "section_id"), uuid_field(&map, "user_id"))
    {
        (Ok(section_id), Ok(user_id)) => (section_id, user_id),
        (first, second) => {
            let errors = [first.err(), second.err()].into_iter().flatten().collect();
            return Err(ApiError::from(common::problem::Problem::validation(errors)));
        }
    };
    let (test_id, skill) = library::section_test(&state.pool, user_id, section_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let test = match library::get_test(&state.pool, user_id, test_id).await {
        Ok(test) => test,
        Err(LibraryError::Withdrawn) => return Err(test_withdrawn()),
        Err(other) => return Err(other.into()),
    };
    let tree = load_latest_section(&state.pool, user_id, test_id, skill, StateFilter::Complete)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let facts = library::section_facts(&state.pool, user_id, &[test_id])
        .await?
        .remove(&test_id)
        .unwrap_or_default()
        .into_iter()
        .find(|facts| facts.section_id == section_id)
        .ok_or_else(ApiError::not_found)?;
    let refusals = reasons(&facts);
    if !refusals.is_empty() {
        let errors = refusals
            .into_iter()
            .map(|reason| FieldError::new("section_id", reason.as_str()))
            .collect();
        return Err(ApiError::from(common::problem::Problem::validation(errors)));
    }
    let question_ids = snapshots::question_ids(&state.pool, tree.head.version_id).await?;
    let file_ids: Vec<Uuid> = tree.content.audio.iter().map(|file| file.file_id).collect();
    let file_hashes = snapshots::file_hashes(&state.pool, user_id, &file_ids).await?;
    let labels = labels::load(&state.pool, user_id, &[test_id])
        .await?
        .labels
        .remove(&test_id)
        .unwrap_or_default();
    let topic_of = |part: i32| {
        i16::try_from(part)
            .ok()
            .and_then(|part| labels.part_topic(part))
            .map(|label| label.value)
    };
    let built = snapshot::build(
        &tree.content,
        &Ids {
            version_id: tree.head.version_id,
            test_id,
            section_id,
            skill: skill.as_str(),
            question_ids: &question_ids,
            answer_group_ids: &tree.answer_group_ids,
            file_hashes: &file_hashes,
            source_kind: &test.source,
            trust: &test.trust,
            topic_of: &topic_of,
        },
    )
    .ok_or_else(|| {
        tracing::error!("a complete version has a question or a file without a stored record");
        ApiError::from(common::problem::Problem::internal())
    })?;
    let body = serde_json::to_value(&built).map_err(|error| {
        tracing::error!(error = %error, "cannot write the snapshot");
        ApiError::from(common::problem::Problem::internal())
    })?;
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

fn test_withdrawn() -> ApiError {
    ApiError::new(
        StatusCode::GONE,
        "TEST_WITHDRAWN",
        "This test is no longer available.",
    )
}
