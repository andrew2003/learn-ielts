use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use common::problem::{FieldError, Problem};
use serde_json::Value;

/// What a handler returns when it cannot answer with success. The optional pair is one extra
/// member of the problem body (`attempt_id` of `ACTIVE_ATTEMPT_EXISTS`).
#[derive(Debug)]
pub struct ApiError(pub Box<Problem>, pub Option<(&'static str, Value)>);

impl ApiError {
    pub fn new(status: StatusCode, code: &str, title: &str) -> Self {
        Self::from(Problem::new(status, code, title))
    }

    pub fn with_errors(
        status: StatusCode,
        code: &str,
        title: &str,
        errors: Vec<FieldError>,
    ) -> Self {
        Self::from(Problem::new(status, code, title).with_errors(errors))
    }

    #[must_use]
    pub fn with_detail(mut self, detail: &str) -> Self {
        self.0 = Box::new((*self.0).with_detail(detail));
        self
    }

    #[must_use]
    pub fn with_member(mut self, name: &'static str, value: Value) -> Self {
        self.1 = Some((name, value));
        self
    }

    pub fn not_found() -> Self {
        Self::from(Problem::not_found())
    }

    pub fn status(&self) -> u16 {
        self.0.status
    }
}

impl From<Problem> for ApiError {
    fn from(problem: Problem) -> Self {
        Self(Box::new(problem), None)
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        // The database error text names constraints and columns, never the values.
        tracing::error!(error = %error, "database error");
        Self::from(Problem::internal())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let Self(problem, extra) = self;
        let Some((name, value)) = extra else {
            return (*problem).into_response();
        };
        let mut body = serde_json::to_value(&*problem).unwrap_or(Value::Null);
        if let Value::Object(map) = &mut body {
            map.insert(name.to_owned(), value);
        }
        let mut response = (*problem).into_response();
        *response.body_mut() = Body::from(serde_json::to_vec(&body).unwrap_or_default());
        response.headers_mut().remove(header::CONTENT_LENGTH);
        response
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// The problems of the contract that carry their own code.
pub mod problems {
    use super::*;

    pub fn already_submitted() -> ApiError {
        ApiError::new(
            StatusCode::CONFLICT,
            "ALREADY_SUBMITTED",
            "The attempt was submitted.",
        )
    }

    pub fn lease_lost() -> ApiError {
        ApiError::new(
            StatusCode::CONFLICT,
            "ATTEMPT_LEASE_LOST",
            "Another device continued this attempt.",
        )
    }

    pub fn active_attempt_exists(attempt_id: uuid::Uuid) -> ApiError {
        ApiError::new(
            StatusCode::CONFLICT,
            "ACTIVE_ATTEMPT_EXISTS",
            "An exam is already open.",
        )
        .with_member("attempt_id", Value::String(attempt_id.to_string()))
    }

    pub fn annotations_outdated() -> ApiError {
        ApiError::new(
            StatusCode::PRECONDITION_FAILED,
            "ANNOTATIONS_OUTDATED",
            "The list changed; read it again.",
        )
    }

    pub fn test_withdrawn() -> ApiError {
        ApiError::new(
            StatusCode::GONE,
            "TEST_WITHDRAWN",
            "This test is no longer available.",
        )
    }

    pub fn practice_mode_not_available() -> ApiError {
        ApiError::with_errors(
            StatusCode::UNPROCESSABLE_ENTITY,
            "PRACTICE_MODE_NOT_AVAILABLE",
            "Practice mode is not available yet.",
            vec![FieldError::new("mode", "NOT_AVAILABLE")],
        )
    }

    /// The section cannot be an exam; one entry per reason.
    pub fn exam_not_allowed(reasons: &[String]) -> ApiError {
        let errors = reasons
            .iter()
            .map(|reason| FieldError::new("target.id", reason))
            .collect();
        ApiError::with_errors(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXAM_NOT_ALLOWED",
            "This section cannot be taken as an exam.",
            errors,
        )
    }
}
