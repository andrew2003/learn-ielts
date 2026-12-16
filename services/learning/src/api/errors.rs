//! `POST` and `DELETE /api/v1/errors/{error_id}/dispute`: the learner says the machine's marking
//! of an error is wrong, or takes it back (F09-R05). Both are safe to repeat: the state is the
//! answer. An id that is not the caller's, or not a UUID, is a `404`.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;

use common::problem::{FieldError, Problem};

use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::reply::{Reply, require_key};
use crate::app::AppState;
use crate::errors::view::instance_json;
use crate::stats::{self, ModeFilter, Period, Range};
use crate::store::error_instances;
use crate::store::stats as stats_store;

async fn set_dispute(
    state: &AppState,
    caller: UserCaller,
    headers: &HeaderMap,
    id: &str,
    disputed: bool,
) -> ApiResult<Response> {
    require_key(headers)?;
    let id = super::body::parse_id(id)?;
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let done = if disputed {
        error_instances::set_disputed(&mut conn, caller.user_id, id, now).await
    } else {
        error_instances::clear_disputed(&mut conn, caller.user_id, id, now).await
    }
    .map_err(store_error)?;
    if !done {
        return Err(ApiError::not_found());
    }
    let view = error_instances::view_of(&mut conn, caller.user_id, id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    drop(conn);
    let locked = state.lock.locked(caller.user_id, view.section_id).await;
    Ok(Reply::json(StatusCode::OK, instance_json(&view, locked)).into_response())
}

pub fn store_error(error: crate::store::StoreError) -> ApiError {
    tracing::error!(error = %error, "store error");
    ApiError::from(common::problem::Problem::internal())
}

pub async fn dispute(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path(error_id): Path<String>,
) -> ApiResult<Response> {
    set_dispute(&state, caller, &headers, &error_id, true).await
}

pub async fn withdraw_dispute(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path(error_id): Path<String>,
) -> ApiResult<Response> {
    set_dispute(&state, caller, &headers, &error_id, false).await
}

const STATS_FIELDS_ERROR: &str = "INVALID";

/// `GET /api/v1/errors/stats?range=&mode=`: error rates of the caller for a period (F09-R04).
pub async fn stats(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: axum::http::Uri,
) -> ApiResult<Response> {
    let mut range = Range::Days30;
    let mut mode = ModeFilter::All;
    let mut bad = Vec::new();
    for (name, value) in super::body::query_pairs(&uri) {
        match name.as_str() {
            "range" => match Range::parse(&value) {
                Some(parsed) => range = parsed,
                None => bad.push(FieldError::new("range", STATS_FIELDS_ERROR)),
            },
            "mode" => match ModeFilter::parse(&value) {
                Some(parsed) => mode = parsed,
                None => bad.push(FieldError::new("mode", STATS_FIELDS_ERROR)),
            },
            _ => {}
        }
    }
    if !bad.is_empty() {
        return Err(ApiError::from(Problem::validation(bad)));
    }
    let period = Period::ending(state.clock.now(), range);
    let mut conn = state.pool.acquire().await?;
    let wrongs = stats_store::wrong_groups(
        &mut conn,
        caller.user_id,
        mode.as_str(),
        period.previous_from,
        period.from,
        period.to,
    )
    .await
    .map_err(store_error)?;
    let rights = stats_store::right_groups(
        &mut conn,
        caller.user_id,
        mode.as_str(),
        period.previous_from,
        period.from,
        period.to,
    )
    .await
    .map_err(store_error)?;
    drop(conn);
    Ok(Reply::json(
        StatusCode::OK,
        stats::report(range, mode, period, &wrongs, &rights),
    )
    .into_response())
}
