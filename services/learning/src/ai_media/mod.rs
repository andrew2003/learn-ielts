//! The calls this service makes to `ai-media`: translating sentences, composing a lesson and
//! filling the empty fields of a card, each as a job whose result is read later. The code talks to
//! the [`AiMedia`] trait, so a test can script the answers. Sentences, words and meanings are text
//! of the learner: never logged.

use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use uuid::Uuid;

pub mod fake;
pub mod http;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Vi,
    En,
    Both,
}

impl Lang {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::En => "en",
            Self::Both => "both",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "vi" => Some(Self::Vi),
            "en" => Some(Self::En),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub const fn wants_vi(self) -> bool {
        matches!(self, Self::Vi | Self::Both)
    }

    pub const fn wants_en(self) -> bool {
        matches!(self, Self::En | Self::Both)
    }

    /// The smallest language that covers what is missing.
    pub const fn covering(vi: bool, en: bool) -> Option<Self> {
        match (vi, en) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::Vi),
            (false, true) => Some(Self::En),
            (false, false) => None,
        }
    }
}

/// One sentence to translate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceText {
    pub id: Uuid,
    pub text: String,
}

/// A `translate.sentences` job to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateJob {
    pub user_id: Uuid,
    pub section_id: Uuid,
    pub lang: Lang,
    pub dedupe_key: String,
    /// Chosen for this call; a repeat of the same call may use it again.
    pub idempotency_key: Uuid,
    pub sentences: Vec<SentenceText>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translated {
    pub id: Uuid,
    pub vi: Option<String>,
    pub en: Option<String>,
}

/// Where a job is, as the requester reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobState {
    /// Queued or running: it will still finish.
    Pending,
    /// Failed or cancelled: it never will.
    Failed,
    /// Succeeded. A job whose model gave no usable answer has no items.
    Done(Vec<Translated>),
}

/// A `listening.compose` job to make: one AI lesson of a level for one learner. It carries no
/// text of the learner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeJob {
    pub user_id: Uuid,
    /// The id of the request row: the resource of the job, its dedupe key and its idempotency key.
    pub request_id: Uuid,
    pub level: u8,
    pub accent: &'static str,
}

/// Where a compose job is.
#[derive(Debug, Clone, PartialEq)]
pub enum LessonState {
    Pending,
    Failed,
    /// Succeeded. `None`: the model gave no usable lesson. The lesson holds the answers: it is
    /// forwarded to `content` and never parsed, logged or kept.
    Done(Option<Value>),
}

/// A `vocab.autofill` job to make: the empty fields of one card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillJob {
    pub user_id: Uuid,
    pub card_id: Uuid,
    pub dedupe_key: String,
    /// New for every try: the input may have changed since the last one.
    pub idempotency_key: Uuid,
    pub word: String,
    pub pos: Option<String>,
    pub context: Option<String>,
    pub meaning_en: Option<String>,
    pub meaning_vi: Option<String>,
    /// The names of the fields to fill.
    pub want: Vec<&'static str>,
}

/// What the model knew about a word. The values are checked again before they are kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Filled {
    pub known: bool,
    pub fields: Map<String, Value>,
}

/// Where a fill job is.
#[derive(Debug, Clone, PartialEq)]
pub enum FillState {
    Pending,
    Failed,
    /// Succeeded. `None`: the model gave no usable answer.
    Done(Option<Filled>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AiMediaError {
    #[error("ai-media cannot answer now")]
    Unavailable,
    #[error("the quota is used up")]
    QuotaExceeded { retry_after: Duration },
}

pub trait AiMedia: Send + Sync {
    fn create_job<'a>(&'a self, job: &'a TranslateJob)
    -> BoxFuture<'a, Result<Uuid, AiMediaError>>;

    fn job_result<'a>(&'a self, job_id: Uuid) -> BoxFuture<'a, Result<JobState, AiMediaError>>;

    fn compose<'a>(&'a self, job: &'a ComposeJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>>;

    fn lesson_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<LessonState, AiMediaError>>;

    fn create_fill<'a>(&'a self, job: &'a FillJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>>;

    fn fill_result<'a>(&'a self, job_id: Uuid) -> BoxFuture<'a, Result<FillState, AiMediaError>>;
}

/// Used when `AI_MEDIA_URL` is not set: every call says ai-media is unavailable.
pub struct Unconfigured;

impl AiMedia for Unconfigured {
    fn create_job<'a>(
        &'a self,
        _job: &'a TranslateJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn job_result<'a>(&'a self, _job_id: Uuid) -> BoxFuture<'a, Result<JobState, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn compose<'a>(&'a self, _job: &'a ComposeJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn lesson_result<'a>(
        &'a self,
        _job_id: Uuid,
    ) -> BoxFuture<'a, Result<LessonState, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn create_fill<'a>(&'a self, _job: &'a FillJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn fill_result<'a>(&'a self, _job_id: Uuid) -> BoxFuture<'a, Result<FillState, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }
}
