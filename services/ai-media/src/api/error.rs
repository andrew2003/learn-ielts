use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use common::events::EnqueueError;
use common::problem::{FieldError, Problem, code};

use crate::store::StoreError;

/// What a handler returns when it cannot answer with success.
#[derive(Debug)]
pub struct ApiError(pub Box<Problem>);

impl ApiError {
    pub fn new(status: StatusCode, code: &str, title: &str) -> Self {
        Self::from(Problem::new(status, code, title))
    }

    pub fn not_found() -> Self {
        Self::from(Problem::not_found())
    }

    pub fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            code::FORBIDDEN,
            "This service may not do this.",
        )
    }

    pub fn status(&self) -> u16 {
        self.0.status
    }
}

impl From<Problem> for ApiError {
    fn from(problem: Problem) -> Self {
        Self(Box::new(problem))
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        // The database error text names constraints and columns, never the values.
        tracing::error!(error = %error, "database error");
        Self::from(Problem::internal())
    }
}

impl From<EnqueueError> for ApiError {
    fn from(error: EnqueueError) -> Self {
        tracing::error!(error = %error, "cannot write the event");
        Self::from(Problem::internal())
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        tracing::error!(error = %error, "store error");
        Self::from(Problem::internal())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (*self.0).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// The problems of the contract that carry their own code.
pub mod problems {
    use super::*;

    pub fn unknown_kind() -> ApiError {
        ApiError::from(
            Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "UNKNOWN_KIND",
                "This kind of job is not accepted.",
            )
            .with_errors(vec![FieldError::new("kind", "UNKNOWN_KIND")]),
        )
    }

    pub fn no_profile() -> ApiError {
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "NO_PROFILE",
            "No AI profile is active for this kind of job.",
        )
    }

    pub fn already_done() -> ApiError {
        ApiError::new(
            StatusCode::CONFLICT,
            "ALREADY_DONE",
            "The job has already finished.",
        )
    }

    /// `409 NOT_READY` with the members `state` and, for a failed job, `failure`, so a caller can
    /// tell a job that will still finish from one that never will.
    pub fn not_ready(state: &str, failure: Option<&str>) -> Response {
        let problem = Problem::new(
            StatusCode::CONFLICT,
            "NOT_READY",
            "The job has not succeeded yet.",
        );
        let mut body = serde_json::to_value(&problem).unwrap_or_default();
        if let Some(object) = body.as_object_mut() {
            object.insert("state".to_owned(), state.into());
            if let Some(code) = failure {
                object.insert("failure".to_owned(), code.into());
            }
        }
        let mut response = (StatusCode::CONFLICT, axum::Json(body)).into_response();
        response.headers_mut().insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/problem+json"),
        );
        response
    }

    pub fn key_reused() -> ApiError {
        ApiError::new(
            StatusCode::CONFLICT,
            code::IDEMPOTENCY_MISMATCH,
            "This key was used for a different request.",
        )
    }

    pub fn too_large() -> ApiError {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            code::PAYLOAD_TOO_LARGE,
            "The request is too large.",
        )
    }
}
