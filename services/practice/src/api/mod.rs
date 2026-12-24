//! HTTP layer: routing, input checks, who is calling. Rules live in `domain`, SQL in `store`.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post};
use axum::{Json, Router};
use common::problem::Problem;
use serde_json::json;

use crate::app::AppState;

pub mod annotations;
pub mod attempts;
pub mod audit;
pub mod body;
pub mod caller;
pub mod clock;
pub mod error;
pub mod gate;
pub mod history;
pub mod idempotent;
pub mod internal;
pub mod responses;
pub mod result;
pub mod retake;
pub mod reveal;
pub mod submit;
pub mod views;

type Routes = Vec<(&'static str, MethodRouter<Arc<AppState>>)>;

/// The one list of routes. A test compares its paths with the contract, so a route that is not
/// in the contract cannot appear unnoticed.
fn routes() -> Routes {
    vec![
        ("/api/v1/admin/audit/practice", get(audit::list)),
        ("/api/v1/attempts", post(attempts::create_attempt)),
        ("/api/v1/attempts/{attempt_id}", get(attempts::get_attempt)),
        (
            "/api/v1/attempts/{attempt_id}/content",
            get(attempts::get_attempt_content),
        ),
        (
            "/api/v1/attempts/{attempt_id}/claim",
            post(attempts::claim_attempt),
        ),
        (
            "/api/v1/attempts/{attempt_id}/responses",
            axum::routing::patch(responses::save_responses),
        ),
        (
            "/api/v1/attempts/{attempt_id}/annotations",
            get(annotations::get_annotations).put(annotations::put_annotations),
        ),
        (
            "/api/v1/attempts/{attempt_id}/events",
            post(clock::post_event),
        ),
        (
            "/api/v1/attempts/{attempt_id}/heartbeat",
            post(clock::heartbeat),
        ),
        ("/api/v1/attempts/{attempt_id}/leave", post(clock::leave)),
        (
            "/api/v1/attempts/{attempt_id}/submit",
            post(submit::submit_attempt),
        ),
        (
            "/api/v1/attempts/{attempt_id}/result",
            get(result::get_attempt_result),
        ),
        (
            "/api/v1/attempts/{attempt_id}/reveal",
            post(reveal::reveal_answers),
        ),
        (
            "/api/v1/attempts/{attempt_id}/retake",
            post(retake::retake_attempt),
        ),
        ("/api/v1/history", get(history::list)),
        ("/api/v1/sync/attempts", post(responses::sync_attempts)),
        (
            "/internal/v1/attempts/{attempt_id}",
            get(internal::get_attempt_summary),
        ),
        (
            "/internal/v1/attempts/{attempt_id}/detail",
            get(internal::get_attempt_detail),
        ),
        (
            "/internal/v1/users/{user_id}/active-exam",
            get(internal::get_active_exam),
        ),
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
