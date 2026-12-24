//! SQL of this service. Every state change of a job and the event it causes share one
//! transaction.

use common::events::EnqueueError;

pub mod admin_views;
pub mod assign;
pub mod events;
pub mod flow;
pub mod grammar_pool;
pub mod idempotency;
pub mod jobs;
pub mod night_window;
pub mod profiles;
pub mod queue;
pub mod tts;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("event error: {0}")]
    Event(#[from] EnqueueError),
    #[error("stored data cannot be read: {0}")]
    Data(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
