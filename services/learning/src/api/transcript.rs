//! `GET /api/v1/listening/sections/{section_id}/transcript`: the transcript of a Listening
//! section for the learner who may read it, closed while they have an exam open on it
//! (F02-R18). The body is text of a recording and signed links: it is never logged.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use serde_json::to_value;

use super::body::parse_id;
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::reply::Reply;
use crate::app::AppState;
use crate::content::ContentError;

/// How long a caller is told to wait when `content` does not answer.
const RETRY_AFTER_SECONDS: u64 = 5;

pub async fn get_section_transcript(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(section_id): Path<String>,
) -> ApiResult<Response> {
    let section_id = parse_id(&section_id)?;
    if state.lock.locked(caller.user_id, section_id).await {
        return Err(problems::exam_in_progress());
    }
    let found = state
        .content
        .section_transcript(caller.user_id, section_id, true)
        .await
        .map_err(|error| match error {
            ContentError::NotFound => ApiError::not_found(),
            ContentError::NoTranscript => problems::no_transcript(),
            ContentError::Unavailable => problems::try_again(RETRY_AFTER_SECONDS),
        })?;
    let body =
        to_value(&found).map_err(|_| ApiError::from(common::problem::Problem::internal()))?;
    let mut response = Reply::json(StatusCode::OK, body).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}
