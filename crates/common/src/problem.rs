//! The error body of every API: `application/problem+json` as described in the API conventions.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::trace;

/// Fixed upper-case error codes. A code that was released never changes its meaning.
pub mod code {
    pub const BAD_REQUEST: &str = "BAD_REQUEST";
    pub const UNAUTHENTICATED: &str = "UNAUTHENTICATED";
    pub const FORBIDDEN: &str = "FORBIDDEN";
    pub const NOT_FOUND: &str = "NOT_FOUND";
    pub const VALIDATION_FAILED: &str = "VALIDATION_FAILED";
    pub const RATE_LIMITED: &str = "RATE_LIMITED";
    pub const UNAVAILABLE: &str = "UNAVAILABLE";
    pub const INTERNAL: &str = "INTERNAL";
    pub const OTP_RATE_LIMITED: &str = "OTP_RATE_LIMITED";
    pub const OTP_INVALID: &str = "OTP_INVALID";
    pub const OTP_EXPIRED: &str = "OTP_EXPIRED";
    pub const OTP_LOCKED: &str = "OTP_LOCKED";
    pub const REFRESH_REUSED: &str = "REFRESH_REUSED";
    pub const SESSION_REVOKED: &str = "SESSION_REVOKED";
    pub const SESSION_EXPIRED: &str = "SESSION_EXPIRED";
    pub const PRECONDITION_FAILED: &str = "PRECONDITION_FAILED";
    pub const IDEMPOTENCY_KEY_REQUIRED: &str = "IDEMPOTENCY_KEY_REQUIRED";
    pub const IDEMPOTENCY_MISMATCH: &str = "IDEMPOTENCY_MISMATCH";
    pub const IDEMPOTENCY_IN_PROGRESS: &str = "IDEMPOTENCY_IN_PROGRESS";
    pub const MAIL_UNAVAILABLE: &str = "MAIL_UNAVAILABLE";
    pub const PAYLOAD_TOO_LARGE: &str = "PAYLOAD_TOO_LARGE";
}

const TYPE_PREFIX: &str = "https://errors.local/";
const CONTENT_TYPE: &str = "application/problem+json";

/// One field that failed validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldError {
    pub field: String,
    pub code: String,
}

impl FieldError {
    pub fn new(field: &str, code: &str) -> Self {
        Self {
            field: field.to_owned(),
            code: code.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    #[serde(rename = "type")]
    pub type_url: String,
    pub title: String,
    pub status: u16,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub trace_id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<FieldError>,
    #[serde(skip)]
    pub retry_after: Option<u64>,
}

impl Problem {
    /// The trace id is the one of the request being handled (see [`crate::trace`]).
    pub fn new(status: StatusCode, code: &str, title: &str) -> Self {
        Self {
            type_url: format!("{TYPE_PREFIX}{}", kebab_case(code)),
            title: title.to_owned(),
            status: status.as_u16(),
            code: code.to_owned(),
            detail: None,
            trace_id: trace::current(),
            errors: Vec::new(),
            retry_after: None,
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    #[must_use]
    pub fn with_errors(mut self, errors: Vec<FieldError>) -> Self {
        self.errors = errors;
        self
    }

    #[must_use]
    pub fn with_retry_after(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds);
        self
    }

    pub fn bad_request(detail: &str) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            code::BAD_REQUEST,
            "The request is malformed.",
        )
        .with_detail(detail)
    }

    pub fn unauthenticated() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            code::UNAUTHENTICATED,
            "No valid session.",
        )
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, code::NOT_FOUND, "Not found.")
    }

    pub fn validation(errors: Vec<FieldError>) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            code::VALIDATION_FAILED,
            "A field is invalid.",
        )
        .with_errors(errors)
    }

    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            code::INTERNAL,
            "Unexpected failure.",
        )
    }

    pub fn unavailable() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            code::UNAVAILABLE,
            "The service cannot answer now.",
        )
    }

    pub fn status_code(&self) -> StatusCode {
        StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// `OTP_RATE_LIMITED` becomes `otp-rate-limited`.
fn kebab_case(code: &str) -> String {
    code.to_ascii_lowercase().replace('_', "-")
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = self.status_code();
        let retry_after = self.retry_after;
        let body = serde_json::to_vec(&self).unwrap_or_else(|_| b"{}".to_vec());
        let mut response = (status, body).into_response();
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE));
        if let Some(seconds) = retry_after {
            headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use serde_json::Value;

    use super::*;

    async fn body_of(problem: Problem) -> (StatusCode, Option<String>, Value) {
        let response = problem.into_response();
        let status = response.status();
        let retry = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(CONTENT_TYPE)
        );
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, retry, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn problem_has_the_documented_shape() {
        let problem = Problem::new(StatusCode::TOO_MANY_REQUESTS, code::OTP_LOCKED, "Locked.")
            .with_detail("Too many wrong codes.")
            .with_retry_after(30);
        let (status, retry, body) = body_of(problem).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(retry.as_deref(), Some("30"));
        assert_eq!(body["type"], "https://errors.local/otp-locked");
        assert_eq!(body["code"], "OTP_LOCKED");
        assert_eq!(body["status"], 429);
        assert_eq!(body["title"], "Locked.");
        assert_eq!(body["detail"], "Too many wrong codes.");
        assert!(body.get("errors").is_none());
        assert!(body["trace_id"].as_str().is_some_and(|id| !id.is_empty()));
    }

    #[tokio::test]
    async fn validation_problem_lists_fields() {
        let problem = Problem::validation(vec![FieldError::new("email", "INVALID")]);
        let (status, retry, body) = body_of(problem).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(retry, None);
        assert_eq!(body["errors"][0]["field"], "email");
        assert_eq!(body["errors"][0]["code"], "INVALID");
        assert!(body.get("detail").is_none());
    }

    #[test]
    fn type_is_the_code_in_kebab_case() {
        assert_eq!(
            Problem::internal().type_url,
            "https://errors.local/internal"
        );
        assert_eq!(
            Problem::new(StatusCode::CONFLICT, code::IDEMPOTENCY_IN_PROGRESS, "x").type_url,
            "https://errors.local/idempotency-in-progress"
        );
    }
}
