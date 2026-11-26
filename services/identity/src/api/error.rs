use axum::response::{IntoResponse, Response};
use common::events::EnqueueError;
use common::problem::Problem;

/// What a handler returns when it cannot answer with success.
#[derive(Debug)]
pub struct ApiError(pub Box<Problem>);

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

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (*self.0).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
