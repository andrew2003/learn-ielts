//! `/internal/v1/*`: for the gateway, with a service-only internal token.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::auth::Jwks;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use time::Duration;

use super::body::query_pairs;
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::views;
use crate::app::AppState;
use crate::store::sessions;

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
