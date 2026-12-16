//! HTTP layer: routing, input checks, who is calling. Rules live in their own modules, SQL in
//! `store`.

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

pub mod activity;
pub mod body;
pub mod caller;
pub mod dictation;
pub mod error;
pub mod reply;
pub mod transcript;
pub mod translations;

type Routes = Vec<(&'static str, MethodRouter<Arc<AppState>>)>;

/// The paths of the contract that this service does not serve yet, each with the task that
/// will. A test checks that every path of the contract is served or listed here, so a call
/// cannot be forgotten and a served route cannot be left out of the contract.
pub const NOT_YET_SERVED: [(&str, &str); 10] = [
    ("/api/v1/attempts/{attempt_id}/diagnoses", "T-2-05"),
    (
        "/api/v1/attempts/{attempt_id}/diagnoses/{question_id}",
        "T-2-05",
    ),
    (
        "/api/v1/attempts/{attempt_id}/diagnoses/{question_id}/suggestion",
        "T-2-05",
    ),
    ("/api/v1/error-patterns", "T-2-07"),
    ("/api/v1/error-patterns/{pattern_id}", "T-2-07"),
    ("/api/v1/error-patterns/{pattern_id}/status", "T-2-07"),
    ("/api/v1/errors/{error_id}", "T-2-07"),
    ("/api/v1/errors/{error_id}/dispute", "T-2-08"),
    ("/api/v1/errors/stats", "T-2-09"),
    ("/health", "common"),
];

/// The one list of routes.
fn routes() -> Routes {
    vec![
        (
            "/api/v1/listening/sections/{section_id}/transcript",
            get(transcript::get_section_transcript),
        ),
        (
            "/api/v1/listening/sections/{section_id}/translations",
            post(translations::translate_sentences),
        ),
        (
            "/api/v1/listening/dictations",
            post(dictation::save_dictation),
        ),
        ("/api/v1/activity", post(activity::record_activity)),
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
