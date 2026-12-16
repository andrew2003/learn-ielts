use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use common::events::EnqueueError;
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

impl From<EnqueueError> for ApiError {
    fn from(error: EnqueueError) -> Self {
        tracing::error!(error = %error, "cannot write the event");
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

    pub fn exam_in_progress() -> ApiError {
        ApiError::new(StatusCode::CONFLICT, "EXAM_IN_PROGRESS", "Exam in progress").with_detail(
            "An exam is open on this section; the transcript is locked until it is submitted.",
        )
    }

    pub fn words_locked() -> ApiError {
        ApiError::new(StatusCode::CONFLICT, "EXAM_IN_PROGRESS", "Exam in progress")
            .with_detail("An exam is open; word meanings are locked until it is submitted.")
    }

    pub fn no_transcript() -> ApiError {
        ApiError::new(StatusCode::NOT_FOUND, "NO_TRANSCRIPT", "No transcript")
            .with_detail("This section has no transcript.")
    }

    pub fn not_graded() -> ApiError {
        ApiError::new(StatusCode::CONFLICT, "NOT_GRADED", "Not graded yet")
            .with_detail("The attempt has no result yet.")
    }

    /// A service this one depends on does not answer: try again soon.
    pub fn try_again(seconds: u64) -> ApiError {
        ApiError::from(Problem::unavailable().with_retry_after(seconds))
    }
}
