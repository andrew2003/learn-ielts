//! The calls this service makes to `practice`. The code talks to the [`Practice`] trait, so a
//! test can script the answers.

use futures_util::future::BoxFuture;
use uuid::Uuid;

pub mod fake;
pub mod http;

/// The exam a learner has open. Both fields are empty when there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveExam {
    pub attempt_id: Option<Uuid>,
    pub section_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PracticeError {
    #[error("practice cannot answer now")]
    Unavailable,
}

pub trait Practice: Send + Sync {
    fn active_exam<'a>(&'a self, user_id: Uuid)
    -> BoxFuture<'a, Result<ActiveExam, PracticeError>>;
}

/// Used when `PRACTICE_URL` is not set: every call says practice is unavailable.
pub struct Unconfigured;

impl Practice for Unconfigured {
    fn active_exam<'a>(
        &'a self,
        _user_id: Uuid,
    ) -> BoxFuture<'a, Result<ActiveExam, PracticeError>> {
        Box::pin(async { Err(PracticeError::Unavailable) })
    }
}
