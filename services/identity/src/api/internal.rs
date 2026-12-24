//! `/internal/v1/*`: for the gateway, with a service-only internal token.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::auth::Jwks;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use super::body::query_pairs;
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::views;
use crate::app::AppState;
use crate::domain::groups::{Limits, combine_flags};
use crate::store::prefs;
use crate::store::sessions;
use crate::store::{accounts, groups, users};

pub const DEFAULT_SINCE_MINUTES: i64 = 15;
pub const MAX_SINCE_MINUTES: i64 = 60;

pub async fn jwks(State(state): State<Arc<AppState>>, _caller: ServiceCaller) -> Json<Jwks> {
    Json(state.keys.signer().jwks())
}

pub async fn revoked_sessions(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let mut minutes = DEFAULT_SINCE_MINUTES;
    for (name, value) in query_pairs(&uri) {
        if name == "since_minutes" {
            minutes = value
                .parse()
                .ok()
                .filter(|number| (1..=MAX_SINCE_MINUTES).contains(number))
                .ok_or_else(|| {
                    ApiError::from(Problem::validation(vec![FieldError::new(
                        "since_minutes",
                        "INVALID",
                    )]))
                })?;
        }
    }
    let since = state.clock.now() - Duration::minutes(minutes);
    let mut connection = state.pool.acquire().await?;
    let rows = sessions::recently_revoked(&mut connection, since).await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "session_id": row.id,
                "user_id": row.user_id,
                "device_id": row.device_id,
                "revoked_at": views::rfc3339(row.revoked_at),
            })
        })
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}

/// Profile and settings of a learner, with the one version number that only grows.
pub async fn user_profile(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    Path(raw_id): Path<String>,
) -> ApiResult<Response> {
    let not_found = || ApiError::from(Problem::not_found());
    let user_id = Uuid::parse_str(&raw_id).map_err(|_| not_found())?;
    let mut transaction = state.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *transaction)
        .await?;
    let user = accounts::get(&mut transaction, user_id)
        .await?
        .filter(|user| user.account_type == "learner")
        .ok_or_else(not_found)?;
    let (profile, _) = prefs::profile(&mut transaction, user_id).await?;
    let (settings, _) = prefs::settings(&mut transaction, user_id).await?;
    let version = prefs::version_sum(&mut transaction, user_id).await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({
            "user_id": user.id,
            "version": version,
            "tz": user.tz,
            "locale": user.locale,
            "profile": profile.to_json(),
            "settings": settings.to_json(),
        }),
    )
    .into_response())
}

/// What the groups of a user allow right now, for the service that counts the spending.
pub async fn user_limits(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    Path(raw_id): Path<String>,
) -> ApiResult<Response> {
    let not_found = || ApiError::from(Problem::not_found());
    let user_id = Uuid::parse_str(&raw_id).map_err(|_| not_found())?;
    let mut connection = state.pool.acquire().await?;
    if !users::exists(&mut connection, user_id).await? {
        return Err(not_found());
    }
    let grants = groups::active_grants(&mut connection, user_id, state.clock.now()).await?;
    let limits = grants.iter().fold(Limits::default(), |all, (limits, _)| {
        all.most_generous(*limits)
    });
    let flags = combine_flags(grants.into_iter().map(|(_, flags)| flags));
    Ok(Reply::json(
        StatusCode::OK,
        json!({"user_id": user_id, "limits": limits, "flags": flags}),
    )
    .into_response())
}
