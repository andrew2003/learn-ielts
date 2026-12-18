//! `/api/v1/me/profile` and `/api/v1/me/settings`: the learner's study profile and settings.

use std::sync::Arc;

use axum::Extension;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::Problem;
use common::trace::TraceId;
use serde_json::Value;

use super::body::{parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{self, Call, Reply};
use super::me::{precondition_failed, version_from_if_match};
use super::views;
use crate::app::AppState;
use crate::domain::prefs::{
    PROFILE_FIELDS, ProfileData, SETTINGS_FIELDS, Settings, parse_profile, parse_settings_patch,
};
use crate::events;
use crate::store::accounts;
use crate::store::prefs;

fn profile_reply(data: &ProfileData, version: i32) -> Reply {
    Reply::json(StatusCode::OK, data.to_json()).with_header(header::ETAG, &views::etag(version))
}

fn settings_reply(data: &Settings, version: i32) -> Reply {
    Reply::json(StatusCode::OK, data.to_json()).with_header(header::ETAG, &views::etag(version))
}

fn if_match_of(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn stale(if_match: Option<&str>, stored: i32) -> bool {
    if_match.is_some_and(|raw| version_from_if_match(raw) != Some(stored))
}

pub async fn get_profile(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let mut connection = state.pool.acquire().await?;
    let (data, version) = prefs::profile(&mut connection, caller.user_id).await?;
    Ok(profile_reply(&data, version).into_response())
}

pub async fn get_settings(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let mut connection = state.pool.acquire().await?;
    let (data, version) = prefs::settings(&mut connection, caller.user_id).await?;
    Ok(settings_reply(&data, version).into_response())
}

pub async fn save_profile(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    caller: UserCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let if_match = if_match_of(&headers);
    let call = Call {
        scope: caller.user_id,
        method: "PUT",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        put_profile(&state, &trace.0, caller, if_match, &bytes)
    })
    .await
}

async fn put_profile(
    state: &AppState,
    trace_id: &str,
    caller: UserCaller,
    if_match: Option<String>,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let map = parse_object(bytes, &PROFILE_FIELDS)?;
    let next = parse_profile(&map).map_err(|errors| ApiError::from(Problem::validation(errors)))?;
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    accounts::get_for_update(&mut transaction, caller.user_id)
        .await?
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
    let (current, version) = prefs::profile(&mut transaction, caller.user_id).await?;
    if stale(if_match.as_deref(), version) {
        return Err(precondition_failed());
    }
    let changed = next.changed_from(&current);
    if changed.is_empty() {
        return Ok(profile_reply(&current, version));
    }
    let new_version = prefs::save_profile(&mut transaction, caller.user_id, &next, now).await?;
    let event_version = prefs::version_sum(&mut transaction, caller.user_id).await?;
    events::profile_updated(
        &state.outbox,
        &mut transaction,
        caller.user_id,
        event_version,
        &changed,
        trace_id,
    )
    .await?;
    transaction.commit().await?;
    Ok(profile_reply(&next, new_version))
}

pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    caller: UserCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let if_match = if_match_of(&headers);
    let call = Call {
        scope: caller.user_id,
        method: "PATCH",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        patch_settings(&state, &trace.0, caller, if_match, &bytes)
    })
    .await
}

async fn patch_settings(
    state: &AppState,
    trace_id: &str,
    caller: UserCaller,
    if_match: Option<String>,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let map: serde_json::Map<String, Value> = parse_object(bytes, &SETTINGS_FIELDS)?;
    let patch =
        parse_settings_patch(&map).map_err(|errors| ApiError::from(Problem::validation(errors)))?;
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    accounts::get_for_update(&mut transaction, caller.user_id)
        .await?
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
    let (current, version) = prefs::settings(&mut transaction, caller.user_id).await?;
    if stale(if_match.as_deref(), version) {
        return Err(precondition_failed());
    }
    let (next, changed) = current.apply(&patch);
    if changed.is_empty() {
        return Ok(settings_reply(&current, version));
    }
    let new_version = prefs::save_settings(&mut transaction, caller.user_id, &next, now).await?;
    let event_version = prefs::version_sum(&mut transaction, caller.user_id).await?;
    events::profile_updated(
        &state.outbox,
        &mut transaction,
        caller.user_id,
        event_version,
        &changed,
        trace_id,
    )
    .await?;
    transaction.commit().await?;
    Ok(settings_reply(&next, new_version))
}
