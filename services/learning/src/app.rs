//! Shared state of the running service and how it is put together.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use common::auth::InternalKey;
use common::events::{Clock, IdGenerator};
use common::problem::Problem;
use serde_json::json;
use sqlx::PgPool;

pub struct AppState {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
    pub internal_key: InternalKey,
}

/// `/health`, `/ready`, trace ids and a problem+json 404. The contract routes come with the API.
pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/ready", get(ready))
        .fallback(not_found)
        .with_state(state)
        .merge(common::health::router())
        .layer(axum::middleware::from_fn(no_store))
        .layer(axum::middleware::from_fn(common::trace::middleware))
}

/// Answers of this service will hold personal data: no cache may keep them.
async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

async fn not_found() -> Response {
    Problem::not_found().into_response()
}

/// `GET /ready`: the database answers. Monitoring only, not in the contract.
async fn ready(State(state): State<Arc<AppState>>) -> Response {
    if let Err(error) = sqlx::query("SELECT 1").execute(&state.pool).await {
        tracing::warn!(error = %error, "database is not reachable");
        return Problem::unavailable().into_response();
    }
    Json(json!({"status": "ready"})).into_response()
}
