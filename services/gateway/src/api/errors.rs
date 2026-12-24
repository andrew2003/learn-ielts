//! The errors the gateway makes itself, all `application/problem+json` with a trace id.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use common::problem::{FieldError, Problem, code};

use crate::config::{RETRY_AFTER_AUTH_SECS, RETRY_AFTER_UPSTREAM_SECS};

pub mod codes {
    pub const APP_TOO_OLD: &str = "APP_TOO_OLD";
    pub const APP_VERSION_INVALID: &str = "APP_VERSION_INVALID";
    pub const CSRF_REJECTED: &str = "CSRF_REJECTED";
    pub const AUTH_UNAVAILABLE: &str = "AUTH_UNAVAILABLE";
    pub const ADMIN_LOCKED_STARTUP: &str = "ADMIN_LOCKED_STARTUP";
    pub const UPSTREAM_UNAVAILABLE: &str = "UPSTREAM_UNAVAILABLE";
    pub const UPSTREAM_TIMEOUT: &str = "UPSTREAM_TIMEOUT";
    pub const TOO_MANY_STREAMS: &str = "TOO_MANY_STREAMS";
    pub const NOT_READY: &str = "NOT_READY";
    pub const METHOD_NOT_ALLOWED: &str = "METHOD_NOT_ALLOWED";
    pub const TWO_FACTOR_REQUIRED: &str = "TWO_FACTOR_REQUIRED";
}

pub fn not_found() -> Response {
    Problem::not_found().into_response()
}

pub async fn method_not_allowed() -> Response {
    Problem::new(
        StatusCode::METHOD_NOT_ALLOWED,
        codes::METHOD_NOT_ALLOWED,
        "This method is not allowed here.",
    )
    .into_response()
}

pub fn app_too_old(minimum: &str) -> Response {
    Problem::new(
        StatusCode::UPGRADE_REQUIRED,
        codes::APP_TOO_OLD,
        "This app version is too old.",
    )
    .with_detail(&format!("The minimum version is {minimum}."))
    .into_response()
}

pub fn app_version_invalid() -> Response {
    Problem::new(
        StatusCode::BAD_REQUEST,
        codes::APP_VERSION_INVALID,
        "The app version is not valid.",
    )
    .into_response()
}

pub fn csrf_rejected() -> Response {
    Problem::new(
        StatusCode::FORBIDDEN,
        codes::CSRF_REJECTED,
        "The request does not come from the app.",
    )
    .into_response()
}

pub fn unauthenticated() -> Response {
    Problem::unauthenticated().into_response()
}

pub fn forbidden() -> Response {
    Problem::new(
        StatusCode::FORBIDDEN,
        code::FORBIDDEN,
        "You are not allowed to do this.",
    )
    .into_response()
}

pub fn two_factor_required() -> Response {
    Problem::new(
        StatusCode::FORBIDDEN,
        codes::TWO_FACTOR_REQUIRED,
        "Two-step sign-in is needed here.",
    )
    .into_response()
}

pub fn session_revoked() -> Response {
    Problem::new(
        StatusCode::UNAUTHORIZED,
        code::SESSION_REVOKED,
        "The session was signed out.",
    )
    .into_response()
}

pub fn auth_unavailable() -> Response {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        codes::AUTH_UNAVAILABLE,
        "Sign-in checks are not available yet.",
    )
    .with_retry_after(RETRY_AFTER_AUTH_SECS)
    .into_response()
}

pub fn admin_locked() -> Response {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        codes::ADMIN_LOCKED_STARTUP,
        "Admin routes are closed while the gateway starts.",
    )
    .with_retry_after(RETRY_AFTER_AUTH_SECS)
    .into_response()
}

pub fn rate_limited(retry_after_secs: u64) -> Response {
    Problem::new(
        StatusCode::TOO_MANY_REQUESTS,
        code::RATE_LIMITED,
        "Too many requests.",
    )
    .with_retry_after(retry_after_secs)
    .into_response()
}

pub fn too_many_streams() -> Response {
    Problem::new(
        StatusCode::TOO_MANY_REQUESTS,
        codes::TOO_MANY_STREAMS,
        "Too many open event streams.",
    )
    .into_response()
}

pub fn payload_too_large() -> Response {
    Problem::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        code::PAYLOAD_TOO_LARGE,
        "The request body is too large.",
    )
    .into_response()
}

pub fn upstream_unavailable() -> Response {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        codes::UPSTREAM_UNAVAILABLE,
        "The service cannot answer now.",
    )
    .with_retry_after(RETRY_AFTER_UPSTREAM_SECS)
    .into_response()
}

pub fn upstream_timeout() -> Response {
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        codes::UPSTREAM_TIMEOUT,
        "The service did not answer in time.",
    )
    .with_retry_after(RETRY_AFTER_UPSTREAM_SECS)
    .into_response()
}

pub fn not_ready(failed: &[&str]) -> Response {
    let errors = failed
        .iter()
        .map(|check| FieldError::new(check, "FAILED"))
        .collect();
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        codes::NOT_READY,
        "Not ready.",
    )
    .with_errors(errors)
    .into_response()
}
