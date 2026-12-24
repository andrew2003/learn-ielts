//! HTTP layer: routing, input checks, who is calling. Rules live in `domain`, SQL in `store`.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post, put};
use axum::{Json, Router};
use common::problem::Problem;
use serde_json::json;

use crate::app::AppState;

pub mod admin;
pub mod caller;
pub mod error;
pub mod jobs;
pub mod tts;

type Routes = Vec<(&'static str, MethodRouter<Arc<AppState>>)>;

/// The one list of routes. A test compares its paths with the contract, so a route that is not
/// in the contract cannot appear unnoticed.
fn routes() -> Routes {
    vec![
        ("/api/v1/jobs/{job_id}", get(jobs::get_job)),
        ("/api/v1/jobs/{job_id}/cancel", post(jobs::cancel_job)),
        ("/api/v1/voices", get(tts::list_voices)),
        ("/api/v1/admin/audit/ai-media", get(admin::list_audit)),
        ("/api/v1/admin/ai/tasks", get(admin::list_tasks)),
        (
            "/api/v1/admin/ai/tasks/{task}/profiles",
            get(admin::list_profiles).post(admin::create_profile),
        ),
        (
            "/api/v1/admin/ai/tasks/{task}/profiles/{version}/advance",
            post(admin::advance),
        ),
        (
            "/api/v1/admin/ai/tasks/{task}/profiles/{version}/discard",
            post(admin::discard),
        ),
        (
            "/api/v1/admin/ai/tasks/{task}/profiles/{version}/impact",
            get(admin::impact),
        ),
        (
            "/api/v1/admin/ai/tasks/{task}/rollback",
            post(admin::rollback),
        ),
        (
            "/api/v1/admin/ai/tasks/{task}/fallback",
            put(admin::set_fallback),
        ),
        ("/api/v1/admin/ai/providers", get(admin::list_providers)),
        ("/internal/v1/jobs", post(jobs::create_job)),
        (
            "/internal/v1/jobs/{job_id}/result",
            get(jobs::get_job_result),
        ),
        ("/internal/v1/tts", post(tts::synthesize_speech)),
        ("/internal/v1/tts/links", post(tts::link_speech)),
        ("/ready", get(ready)),
    ]
}

/// Paths served besides `/health`.
pub fn route_paths() -> Vec<&'static str> {
    routes().into_iter().map(|(path, _)| path).collect()
}

pub fn router(state: Arc<AppState>) -> Router {
    let mut router = Router::new();
    for (path, handler) in routes() {
        router = router.route(path, handler);
    }
    router
        .fallback(not_found)
        .with_state(state)
        .merge(common::health::router())
        .layer(middleware::from_fn(no_store))
        .layer(middleware::from_fn(common::trace::middleware))
}

async fn not_found() -> Response {
    Problem::not_found().into_response()
}

/// Answers of this service hold personal data: no cache may keep them.
async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

/// `GET /ready`: the database answers. Monitoring only, not in the contract.
async fn ready(State(state): State<Arc<AppState>>) -> Response {
    if let Err(error) = sqlx::query("SELECT 1").execute(&state.pool).await {
        tracing::warn!(error = %error, "database is not reachable");
        return Problem::unavailable().into_response();
    }
    Json(json!({"status": "ready"})).into_response()
}
