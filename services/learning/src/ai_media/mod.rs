//! The calls this service makes to `ai-media`: translating sentences, composing a lesson,
//! filling the empty fields of a card, finding phrases and checking a sentence, each as a job whose result is read later; the recorded
//! sound of a word and the links to it. The code talks to the [`AiMedia`] trait, so a test can
//! script the answers. Sentences, words, meanings and links are of the learner: never logged.

use std::collections::HashMap;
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

/// A `vocab.collocations` job to make: the word combinations in the sentences of a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollocationJob {
    pub user_id: Uuid,
    pub section_id: Uuid,
    pub dedupe_key: String,
    /// New for every try.
    pub idempotency_key: Uuid,
    pub sentences: Vec<SentenceText>,
}

/// One combination the model found. The values are checked again before they are kept.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct FoundPhrase {
    pub phrase: String,
    pub pattern: String,
    pub sentence_id: Uuid,
    pub l1_match: String,
    pub meaning_vi: String,
    #[serde(default)]
    pub needs_check: bool,
}

/// Where a collocation job is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhraseState {
    Pending,
    Failed,
    /// Succeeded. A job whose model gave no usable answer found nothing.
    Done(Vec<FoundPhrase>),
}

/// A `vocab.sentence_check` job to make: one sentence the learner wrote with a phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceCheckJob {
    pub user_id: Uuid,
    pub card_id: Uuid,
    pub dedupe_key: String,
    /// New for every try.
    pub idempotency_key: Uuid,
    pub phrase: String,
    pub sentence: String,
}

/// What the model said. The values are checked again before they are kept.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Checked {
    pub verdict: String,
    pub comment_vi: String,
    pub comment_en: String,
    #[serde(default)]
    pub suggestion: Option<String>,
}

/// Where a sentence check is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckState {
    Pending,
    Failed,
    /// Succeeded. `None`: the model gave no usable answer.
    Done(Option<Checked>),
}

/// A `grammar.feedback` job to make: the comment on one sentence the learner wrote for a lesson.
/// The sentence is the learner's text: never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarFeedbackJob {
    pub user_id: Uuid,
    /// The answer that holds the sentence: the resource, the dedupe key and the idempotency key.
    pub answer_id: Uuid,
    pub topic_code: String,
    pub error_codes: Vec<String>,
    pub task_en: String,
    pub sentence: String,
}

/// Where a feedback job is.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedbackState {
    Pending,
    Failed,
    /// Succeeded. `None`: the model gave no usable answer.
    Done(Option<crate::grammar::feedback::Output>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    British,
    American,
}

impl Accent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::British => "british",
            Self::American => "american",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "british" => Some(Self::British),
            "american" => Some(Self::American),
            _ => None,
        }
    }
}

/// The recorded sound of a headword to get, for one learner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechJob {
    pub user_id: Uuid,
    pub text: String,
    /// `ai-media` takes a single short word as `word`, anything else as `sentence`.
    pub unit: &'static str,
    pub accent: Accent,
    /// New for every try: a repeat asks what has become of the sound.
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speech {
    /// The sound exists. `fallback`: it was spoken by another voice than the one asked for.
    Ready { audio_id: Uuid, fallback: bool },
    /// A job is making it: ask again later.
    Pending { job_id: Uuid },
    /// This text or accent cannot be spoken now.
    Unusable,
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

    fn create_collocations<'a>(
        &'a self,
        job: &'a CollocationJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>>;

    fn collocations_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<PhraseState, AiMediaError>>;

    fn create_sentence_check<'a>(
        &'a self,
        job: &'a SentenceCheckJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>>;

    fn sentence_check_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<CheckState, AiMediaError>>;

    fn create_grammar_feedback<'a>(
        &'a self,
        job: &'a GrammarFeedbackJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>>;

    fn grammar_feedback_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<FeedbackState, AiMediaError>>;

    fn speak<'a>(&'a self, job: &'a SpeechJob) -> BoxFuture<'a, Result<Speech, AiMediaError>>;

    /// A short-lived link for each of these sounds the learner may hear; at most 100 ids.
    fn audio_links<'a>(
        &'a self,
        user_id: Uuid,
        audio_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>, AiMediaError>>;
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

    fn create_collocations<'a>(
        &'a self,
        _job: &'a CollocationJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn collocations_result<'a>(
        &'a self,
        _job_id: Uuid,
    ) -> BoxFuture<'a, Result<PhraseState, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn create_sentence_check<'a>(
        &'a self,
        _job: &'a SentenceCheckJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn sentence_check_result<'a>(
        &'a self,
        _job_id: Uuid,
    ) -> BoxFuture<'a, Result<CheckState, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn create_grammar_feedback<'a>(
        &'a self,
        _job: &'a GrammarFeedbackJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn grammar_feedback_result<'a>(
        &'a self,
        _job_id: Uuid,
    ) -> BoxFuture<'a, Result<FeedbackState, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn speak<'a>(&'a self, _job: &'a SpeechJob) -> BoxFuture<'a, Result<Speech, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }

    fn audio_links<'a>(
        &'a self,
        _user_id: Uuid,
        _audio_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>, AiMediaError>> {
        Box::pin(async { Err(AiMediaError::Unavailable) })
    }
}
