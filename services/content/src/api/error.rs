use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use common::events::EnqueueError;
use common::problem::{FieldError, Problem, code};
use serde_json::Value;

use crate::store::objects::ObjectError;

/// What a handler returns when it cannot answer with success. The optional pair is one extra
/// member of the problem body (`existing_import_id` of a duplicate import).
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

impl From<EnqueueError> for ApiError {
    fn from(error: EnqueueError) -> Self {
        tracing::error!(error = %error, "cannot write the event");
        Self::from(Problem::internal())
    }
}

impl From<ObjectError> for ApiError {
    fn from(error: ObjectError) -> Self {
        tracing::error!(error = %error, "file store error");
        Self::from(Problem::unavailable())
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

    pub fn file_too_large() -> ApiError {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "FILE_TOO_LARGE",
            "The file is too large.",
        )
    }

    pub fn unsupported_file_type() -> ApiError {
        ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_FILE_TYPE",
            "This file type is not accepted.",
        )
    }

    pub fn type_mismatch() -> ApiError {
        ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "TYPE_MISMATCH",
            "The file is not what its name says.",
        )
    }

    pub fn parts_missing(missing: &[i32]) -> ApiError {
        let errors = missing
            .iter()
            .map(|n| FieldError::new(&format!("etags[{}]", n - 1), "MISSING"))
            .collect();
        ApiError::with_errors(
            StatusCode::CONFLICT,
            "PARTS_MISSING",
            "Some parts are missing.",
            errors,
        )
    }

    pub fn file_corrupt() -> ApiError {
        ApiError::with_errors(
            StatusCode::UNPROCESSABLE_ENTITY,
            "FILE_CORRUPT",
            "The file is damaged.",
            vec![FieldError::new("size_bytes", "SIZE_MISMATCH")],
        )
    }

    pub fn in_use() -> ApiError {
        ApiError::new(
            StatusCode::CONFLICT,
            "IN_USE",
            "The file is used by an import.",
        )
    }

    pub fn too_many_open_uploads(retry_after: u64) -> ApiError {
        ApiError::from(
            Problem::new(
                StatusCode::TOO_MANY_REQUESTS,
                code::RATE_LIMITED,
                "Too many uploads are open.",
            )
            .with_retry_after(retry_after),
        )
    }
}
