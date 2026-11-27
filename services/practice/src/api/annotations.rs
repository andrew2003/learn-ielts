//! Highlights, notes and marks.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::json;

use super::body::{
    ANNOTATIONS_BODY_BYTES, field_error, lease_token, parse_id, parse_object, read_body,
};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Reply, require_key};
use crate::app::AppState;
use crate::domain::{annotations as checks, lease};
use crate::store::{annotations, attempts, snapshots};

/// `GET /api/v1/attempts/{attempt_id}/annotations`
pub async fn get_annotations(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let mut conn = state.pool.acquire().await?;
    attempts::get_owned(&mut conn, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let (items, version) = annotations::get(&mut conn, id).await?;
    Ok(Reply::json(StatusCode::OK, json!({"items": items, "version": version})).into_response())
}

/// `PUT /api/v1/attempts/{attempt_id}/annotations`
pub async fn put_annotations(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    require_key(&headers)?;
    let questions = {
        let mut conn = state.pool.acquire().await?;
        attempts::get_owned(&mut conn, caller.user_id, id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        snapshots::get(&mut conn, id)
            .await?
            .ok_or_else(ApiError::not_found)?
            .question_ids()
    };
    let bytes = read_body(request_body, ANNOTATIONS_BODY_BYTES).await?;
    let map = parse_object(&bytes, &["lease_token", "version", "items"])?;
    let token = lease_token(&map)?;
    let version = match map.get("version") {
        None => return Err(field_error("version", "REQUIRED")),
        Some(found) => found
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .filter(|number| *number >= 0)
            .ok_or_else(|| field_error("version", "INVALID"))?,
    };
    let items = checks::parse_items(map.get("items"), &questions)
        .map_err(|errors: Vec<FieldError>| ApiError::from(Problem::validation(errors)))?;
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let (row, hash) = attempts::lock_owned(&mut tx, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if row.state().is_submitted() {
        return Err(problems::already_submitted());
    }
    if !lease::matches(token, &hash) {
        return Err(problems::lease_lost());
    }
    let (_, stored_version) = annotations::get(&mut tx, id).await?;
    if stored_version != version {
        return Err(problems::annotations_outdated());
    }
    let new_version = annotations::replace(&mut tx, id, &items, now).await?;
    attempts::touch_lease(&mut tx, id, now).await?;
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": items, "version": new_version}),
    )
    .into_response())
}
