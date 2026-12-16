//! What the classifier of ai-media reads about a finished Listening test
//! (`GET /internal/v1/versions/{version_id}/material`). Only `ai-media` may ask, and only while
//! the job it names is waiting for this version. The body holds transcript text: never cached,
//! never logged. It carries no answer, no key, no option and no evidence.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use uuid::Uuid;

use super::body::{parse_id, query_pairs};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use crate::app::AppState;
use crate::domain::classify::{PURPOSE, SKILL};
use crate::store::classify;

const SERVICE: &str = "ai-media";

fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

fn read_query(uri: &Uri) -> ApiResult<Uuid> {
    let pairs = query_pairs(uri);
    let once = |name: &str| -> ApiResult<Option<&str>> {
        let mut found = pairs.iter().filter(|(key, _)| key == name);
        match (found.next(), found.next()) {
            (None, _) => Ok(None),
            (Some((_, value)), None) => Ok(Some(value.as_str())),
            (Some(_), Some(_)) => Err(invalid(name, "INVALID")),
        }
    };
    if once("purpose")? != Some(PURPOSE) {
        return Err(invalid("purpose", "INVALID"));
    }
    if once("skill")? != Some(SKILL) {
        return Err(invalid("skill", "INVALID"));
    }
    match once("job_id")? {
        None => Err(invalid("job_id", "REQUIRED")),
        Some(text) => Uuid::parse_str(text).map_err(|_| invalid("job_id", "INVALID")),
    }
}

/// `GET /internal/v1/versions/{version_id}/material`
pub async fn get_version_material(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    Path(version_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    if caller.service != SERVICE {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "This service may not read the material.",
        ));
    }
    let version_id = parse_id(&version_id)?;
    let job_id = read_query(&uri)?;
    let test_id = classify::readable_version(&state.pool, version_id, job_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tracing::info!(%job_id, purpose = PURPOSE, %version_id, "classification material read");
    let body = classify::material(&state.pool, test_id, version_id).await?;
    let mut response = Reply::json(StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
