//! What can go wrong inside a unit of store work that also writes events.

use common::events::EnqueueError;

use super::attempts::ApplyError;

#[derive(Debug)]
pub enum StoreError {
    Db(sqlx::Error),
    Event(EnqueueError),
    /// A move the table of states does not allow. The caller checked first, so this means a
    /// bug or a row changed by hand.
    Transition,
    /// The row is gone (deleted while the work ran).
    Missing,
}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error)
    }
}

impl From<EnqueueError> for StoreError {
    fn from(error: EnqueueError) -> Self {
        Self::Event(error)
    }
}

impl From<ApplyError> for StoreError {
    fn from(error: ApplyError) -> Self {
        match error {
            ApplyError::NotFound => Self::Missing,
            ApplyError::Invalid(_) => Self::Transition,
            ApplyError::Db(error) => Self::Db(error),
        }
    }
}
