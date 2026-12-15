//! The calls this service makes to `ai-media`: ask for a job and read its result. The driver
//! talks to the [`AiMedia`] trait, so a test can script the answers.

use futures_util::future::BoxFuture;
use serde_json::Value;
use uuid::Uuid;

pub mod fake;
pub mod http;

/// A job to ask for. `idempotency_key` is made from the step it belongs to, so asking twice
/// gives the same job back.
#[derive(Debug, Clone, PartialEq)]
pub struct NewJob {
    pub kind: String,
    pub user_id: Uuid,
    /// What the job is about, as ai-media names it: `import` or `version`.
    pub resource_type: String,
    pub resource_id: Uuid,
    pub dedupe_key: String,
    pub idempotency_key: Uuid,
    pub input: Value,
}

impl NewJob {
    /// How soon the job should run. Answers an AI proposes to a draft can wait a few minutes; the
    /// steps a person waits for cannot.
    pub fn priority(&self) -> &'static str {
        if self.kind == crate::domain::answer_suggest::KIND
            || self.kind == crate::domain::classify::KIND
        {
            "minutes"
        } else {
            "now"
        }
    }
}

/// What a finished job answers. A wrong shape from the model is `output: None` with a
/// `NEEDS_CHECK` warning at the root.
#[derive(Debug, Clone, PartialEq)]
pub struct JobResult {
    pub schema: String,
    pub output: Option<Value>,
    pub warnings: Vec<ResultWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultWarning {
    pub path: String,
    pub code: String,
}

/// The text holds no body of an answer and no address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    #[error("ai-media cannot be reached or is busy; try again")]
    Retryable,
    #[error("ai-media refused the request")]
    Permanent,
}

pub trait AiMedia: Send + Sync {
    fn create_job<'a>(&'a self, job: &'a NewJob) -> BoxFuture<'a, Result<Uuid, ClientError>>;

    fn result<'a>(
        &'a self,
        job_id: Uuid,
        import_id: Uuid,
    ) -> BoxFuture<'a, Result<JobResult, ClientError>>;
}
