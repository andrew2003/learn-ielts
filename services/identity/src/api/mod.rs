//! HTTP layer: routing, input checks, who is calling. Rules live in `domain`, SQL in `store`.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, patch, post, put};
use axum::{Json, Router};
use common::problem::Problem;
use serde_json::json;

use crate::app::AppState;

pub mod admin_groups;
pub mod admin_users;
pub mod auth;
pub mod body;
pub mod caller;
pub mod cookies;
pub mod error;
pub mod idempotent;
pub mod internal;
pub mod me;
pub mod prefs;
pub mod two_factor;
pub mod views;

type Routes = Vec<(&'static str, MethodRouter<Arc<AppState>>)>;

/// The one list of routes. A test compares its paths with the contract, so a route that is not
/// in the contract cannot appear unnoticed.
fn routes() -> Routes {
    vec![
        ("/api/v1/auth/otp", post(auth::request_otp)),
        ("/api/v1/auth/otp/verify", post(auth::verify_otp)),
        ("/api/v1/auth/refresh", post(auth::refresh)),
        ("/api/v1/auth/logout", post(auth::logout)),
        ("/api/v1/me", get(me::get_me).patch(me::update_me)),
        (
            "/api/v1/me/profile",
            get(prefs::get_profile).put(prefs::save_profile),
        ),
        (
            "/api/v1/me/settings",
            get(prefs::get_settings).patch(prefs::update_settings),
        ),
        ("/api/v1/me/devices", get(me::list_devices)),
        (
            "/api/v1/me/devices/{device_id}",
            axum::routing::delete(me::revoke_device),
        ),
        ("/api/v1/auth/2fa", get(two_factor::status)),
        ("/api/v1/auth/2fa/setup", post(two_factor::setup)),
        ("/api/v1/auth/2fa/verify", post(two_factor::verify)),
        ("/api/v1/auth/2fa/recovery", post(two_factor::recover)),
        ("/api/v1/auth/step-up", post(two_factor::step_up)),
        ("/api/v1/admin/users", get(admin_users::list)),
        ("/api/v1/admin/users/{user_id}", get(admin_users::detail)),
        (
            "/api/v1/admin/users/{user_id}/lock",
            post(admin_users::lock),
        ),
        (
            "/api/v1/admin/users/{user_id}/unlock",
            post(admin_users::unlock),
        ),
        (
            "/api/v1/admin/users/{user_id}/roles",
            put(admin_users::set_roles),
        ),
        (
            "/api/v1/admin/users/{user_id}/groups",
            put(admin_users::set_groups),
        ),
        (
            "/api/v1/admin/groups",
            get(admin_groups::list).post(admin_groups::create),
        ),
        (
            "/api/v1/admin/groups/{group_id}",
            patch(admin_groups::update).delete(admin_groups::remove),
        ),
        ("/api/v1/admin/audit/identity", get(audit_log)),
        ("/internal/v1/jwks", get(internal::jwks)),
        (
            "/internal/v1/sessions/revoked",
            get(internal::revoked_sessions),
        ),
        (
            "/internal/v1/users/{user_id}/profile",
            get(internal::user_profile),
        ),
        (
            "/internal/v1/users/{user_id}/limits",
            get(internal::user_limits),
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

async fn audit_log(
    State(state): State<Arc<AppState>>,
    _admin: caller::AdminCaller,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let now = state.clock.now();
    common::audit::serve(&state.pool, &state.internal_key, now, &headers, &uri).await
}

async fn not_found() -> Response {
    Problem::not_found().into_response()
}

/// Answers of this service hold sessions and personal data: no cache may keep them.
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
    match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => Json(json!({"status": "ready"})).into_response(),
        Err(error) => {
            tracing::warn!(error = %error, "database is not reachable");
            Problem::unavailable().into_response()
        }
    }
}
