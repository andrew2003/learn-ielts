//! Every write of this service runs through [`run`]: it checks the `Idempotency-Key`, answers a
//! repeat from the stored result, and stores the result of a success.

use std::future::Future;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use common::problem::{Problem, code};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::error::{ApiError, ApiResult};
use crate::app::AppState;
use crate::store::idempotency::{self, Begin, Slot};

pub const IDEMPOTENCY_KEY_HEADER: &str = "Idempotency-Key";
pub const REPLAYED_HEADER: &str = "Idempotent-Replayed";

/// The answer of a handler: status, optional JSON body, and headers (cookies, `ETag`).
#[derive(Debug)]
pub struct Reply {
    pub status: StatusCode,
    pub body: Option<Value>,
    pub headers: Vec<(HeaderName, HeaderValue)>,
}

impl Reply {
    pub fn json(status: StatusCode, body: Value) -> Self {
        Self {
            status,
            body: Some(body),
            headers: Vec::new(),
        }
    }

    pub fn empty(status: StatusCode) -> Self {
        Self {
            status,
            body: None,
            headers: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_header(mut self, name: HeaderName, value: &str) -> Self {
        if let Ok(value) = HeaderValue::from_str(value) {
            self.headers.push((name, value));
        }
        self
    }

    pub fn into_response(self) -> Response {
        let mut response = build(self.status, self.body.as_ref());
        for (name, value) in self.headers {
            response.headers_mut().append(name, value);
        }
        response
    }
}

fn build(status: StatusCode, body: Option<&Value>) -> Response {
    let mut response = match body {
        Some(value) => {
            let bytes = serde_json::to_vec(value).unwrap_or_default();
            let mut response = Response::new(Body::from(bytes));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            response
        }
        None => Response::new(Body::empty()),
    };
    *response.status_mut() = status;
    response
}

/// What identifies one call for the key: who, which route, the raw body.
pub struct Call<'a> {
    /// The caller's user id, or the nil UUID when nobody is signed in.
    pub scope: Uuid,
    pub method: &'static str,
    pub path: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a [u8],
    /// A repeat of a call that answered `201` is answered `200`.
    pub replay_created_as_ok: bool,
}

/// Checks that the write carries an `Idempotency-Key` that is a UUID, without storing a replay
/// (for calls that are safe to repeat by their own state).
pub fn require_key(headers: &HeaderMap) -> ApiResult<Uuid> {
    key_of(headers)
}

fn key_of(headers: &HeaderMap) -> ApiResult<Uuid> {
    headers
        .get(IDEMPOTENCY_KEY_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| Uuid::parse_str(text.trim()).ok())
        .ok_or_else(|| {
            ApiError::from(Problem::new(
                StatusCode::BAD_REQUEST,
                code::IDEMPOTENCY_KEY_REQUIRED,
                "An Idempotency-Key header with a UUID is required.",
            ))
        })
}

/// Runs `action` once per key. Only a success (2xx) is remembered; any other answer forgets the
/// key, so the person can fix the request and send it again with the same key.
pub async fn run<F, Fut>(state: &AppState, call: Call<'_>, action: F) -> ApiResult<Response>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ApiResult<Reply>>,
{
    let key = key_of(call.headers)?;
    let slot = Slot {
        scope: call.scope,
        method: call.method.to_owned(),
        path: call.path.to_owned(),
        key,
    };
    let request_hash = Sha256::digest(call.body).to_vec();
    match idempotency::begin(&state.pool, &slot, &request_hash, state.clock.now()).await? {
        Begin::Mismatch => Err(ApiError::from(Problem::new(
            StatusCode::CONFLICT,
            code::IDEMPOTENCY_MISMATCH,
            "This key was used for a different request.",
        ))),
        Begin::InProgress => Err(ApiError::from(Problem::new(
            StatusCode::CONFLICT,
            code::IDEMPOTENCY_IN_PROGRESS,
            "This request is still being handled.",
        ))),
        Begin::Replay { status, body } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            let status = if call.replay_created_as_ok && status == StatusCode::CREATED {
                StatusCode::OK
            } else {
                status
            };
            let mut response = build(status, body.as_ref());
            response
                .headers_mut()
                .insert(REPLAYED_HEADER, HeaderValue::from_static("true"));
            Ok(response)
        }
        Begin::Fresh => match action().await {
            Ok(reply) if reply.status.is_success() => {
                idempotency::complete(
                    &state.pool,
                    &slot,
                    reply.status.as_u16(),
                    reply.body.as_ref(),
                )
                .await?;
                Ok(reply.into_response())
            }
            Ok(reply) => {
                idempotency::abandon(&state.pool, &slot).await?;
                Ok(reply.into_response())
            }
            Err(error) => {
                if let Err(abandon_error) = idempotency::abandon(&state.pool, &slot).await {
                    tracing::error!(error = %abandon_error, "cannot release an idempotency key");
                }
                Err(error)
            }
        },
    }
}
