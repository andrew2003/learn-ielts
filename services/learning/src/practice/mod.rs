//! The calls this service makes to `practice`. The code talks to the [`Practice`] trait, so a
//! test can script the answers.

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;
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

/// A sentence of the transcript that holds the answer. Text of a recording: never logged.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Evidence {
    pub text: String,
    #[serde(default)]
    pub start_ms: Option<i32>,
    #[serde(default)]
    pub end_ms: Option<i32>,
}

/// The "in either order" group a question belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DetailGroup {
    pub id: Uuid,
    pub questions: Vec<i32>,
}

/// One question of a graded attempt, right or wrong. `given` and `accepted` are the learner's
/// answer and the key: they are never logged.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DetailQuestion {
    pub question_id: Uuid,
    pub number: i32,
    pub part: i32,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    pub correct: bool,
    /// A string, a list of strings or null.
    pub given: Value,
    pub accepted: Vec<String>,
    #[serde(default)]
    pub evidence: Option<Evidence>,
    #[serde(default)]
    pub group: Option<DetailGroup>,
    /// The topic label of the part the question belongs to.
    #[serde(default)]
    pub topic: Option<String>,
}

/// The contract `AttemptDetail` of `practice`: every question the attempt covers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AttemptDetail {
    pub attempt_id: Uuid,
    pub user_id: Uuid,
    pub skill: String,
    pub mode: String,
    pub section_id: Uuid,
    pub test_id: Uuid,
    pub version_id: Uuid,
    pub grade_version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub graded_at: OffsetDateTime,
    #[serde(default)]
    pub flags: Vec<String>,
    pub questions: Vec<DetailQuestion>,
    // What follows feeds the statistics. An attempt saved before `practice` kept these has none.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub submitted_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub max: Option<i32>,
    #[serde(default)]
    pub band: Option<f64>,
    /// Why there is no band, such as `BELOW_4`.
    #[serde(default)]
    pub band_note: Option<String>,
    #[serde(default)]
    pub band_table_version: Option<i32>,
    #[serde(default)]
    pub source_kind: Option<String>,
    #[serde(default)]
    pub trust: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DetailError {
    #[error("the attempt does not exist or is not the user's")]
    NotFound,
    #[error("the attempt has no such grade yet")]
    NotGraded,
    #[error("practice cannot answer now")]
    Unavailable,
}

/// What an attempt of the learner is, graded or not. Holds no answer and no key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AttemptSummary {
    pub attempt_id: Uuid,
    pub mode: String,
    pub skill: String,
    pub state: String,
    pub section_id: Uuid,
}

pub trait Practice: Send + Sync {
    fn active_exam<'a>(&'a self, user_id: Uuid)
    -> BoxFuture<'a, Result<ActiveExam, PracticeError>>;

    /// The graded questions of an attempt of this user. `grade_version` `None` is the newest.
    fn attempt_detail<'a>(
        &'a self,
        user_id: Uuid,
        attempt_id: Uuid,
        grade_version: Option<i32>,
    ) -> BoxFuture<'a, Result<AttemptDetail, DetailError>>;

    /// An attempt of this user; `NotFound` when it is not theirs.
    fn attempt_summary<'a>(
        &'a self,
        user_id: Uuid,
        attempt_id: Uuid,
    ) -> BoxFuture<'a, Result<AttemptSummary, DetailError>>;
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

    fn attempt_detail<'a>(
        &'a self,
        _user_id: Uuid,
        _attempt_id: Uuid,
        _grade_version: Option<i32>,
    ) -> BoxFuture<'a, Result<AttemptDetail, DetailError>> {
        Box::pin(async { Err(DetailError::Unavailable) })
    }

    fn attempt_summary<'a>(
        &'a self,
        _user_id: Uuid,
        _attempt_id: Uuid,
    ) -> BoxFuture<'a, Result<AttemptSummary, DetailError>> {
        Box::pin(async { Err(DetailError::Unavailable) })
    }
}
