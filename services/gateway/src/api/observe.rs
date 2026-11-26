//! The layers around every request: client claims removed, a trace id, panic protection and
//! the access log.

use std::panic::AssertUnwindSafe;
use std::time::Instant;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use common::problem::Problem;
use common::trace;
use futures_util::FutureExt;

use super::headers::strip_identity_claims;
use crate::domain::routes::log_group;

/// The user in the access log: the first eight bytes of SHA-256 of the user id, in hex.
#[derive(Debug, Clone)]
pub struct UserHash(pub String);

/// Wraps `router` in the layers every gateway response goes through. Outermost first: the
/// client's identity headers are removed, the trace id is made, then a panic becomes a plain
/// `500` and the request is logged.
pub fn guard(router: Router) -> Router {
    router
        .layer(from_fn(observe))
        .layer(from_fn(trace::middleware))
        .layer(from_fn(strip_claims))
}

async fn strip_claims(mut request: Request, next: Next) -> Response {
    strip_identity_claims(request.headers_mut());
    next.run(request).await
}

async fn observe(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let group = log_group(request.uri().path());
    let started = Instant::now();
    let outcome = AssertUnwindSafe(next.run(request)).catch_unwind().await;
    let response = outcome.unwrap_or_else(|_| {
        tracing::error!(group, "a handler failed unexpectedly");
        Problem::internal().into_response()
    });
    let user = response
        .extensions()
        .get::<UserHash>()
        .map_or("-", |hash| hash.0.as_str())
        .to_owned();
    tracing::info!(
        method = %method,
        group,
        status = response.status().as_u16(),
        duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        trace_id = %trace::current(),
        user = %user,
        "request"
    );
    response
}
