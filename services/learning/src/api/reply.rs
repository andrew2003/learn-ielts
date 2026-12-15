//! The answer of a handler and the `Idempotency-Key` header. The stored-key part (a repeat of a
//! write answered from the stored result) is added by the first unit that has a write.

use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use common::problem::{Problem, code};
use serde_json::Value;
use uuid::Uuid;

use super::error::{ApiError, ApiResult};

pub const IDEMPOTENCY_KEY_HEADER: &str = "Idempotency-Key";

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
