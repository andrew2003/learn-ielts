//! The calls this service makes to `content`. The code talks to the [`Content`] trait, so a
//! test can script the answers.

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

pub mod fake;
pub mod http;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioLink {
    pub part: i32,
    pub url: String,
    pub expires_at: String,
    pub duration_ms: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptWord {
    pub text: String,
    pub start_ms: i32,
    pub end_ms: i32,
    pub low_confidence: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptSentence {
    pub id: Uuid,
    pub part: i32,
    pub index: i32,
    pub text: String,
    pub speaker: Option<String>,
    pub start_ms: i32,
    pub end_ms: i32,
    pub question_numbers: Vec<i32>,
    pub words: Vec<TranscriptWord>,
}

/// What `content` gives for a section. Only the fields of the public contract: a field that is
/// not named here is dropped when the answer is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionTranscript {
    pub section_id: Uuid,
    pub audio: Vec<AudioLink>,
    pub sentences: Vec<TranscriptSentence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioState {
    Ready,
    Missing,
}

impl AudioState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Missing => "missing",
        }
    }
}

/// An AI lesson of the learner that they have not done.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Candidate {
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub title: String,
    pub level: i32,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    pub audio: AudioState,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The link to the recording of a [`Clip`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ClipAudio {
    pub url: String,
    pub expires_at: String,
}

/// A place where a word is said in the audio of the learner. Holds the text of a recording and a
/// signed link: never logged.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Clip {
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub sentence_id: Uuid,
    pub test_title: String,
    pub text: String,
    pub accent: Option<String>,
    pub audio: ClipAudio,
    /// Positions inside the file behind `audio.url`.
    pub start_ms: i32,
    pub end_ms: i32,
}

/// Whose test a lesson is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonSource {
    Own,
    AiMade,
}

/// A Listening part of the learner that has questions and audio.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ListeningPart {
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub source: LessonSource,
    /// Only for an AI lesson.
    pub level: Option<i32>,
    pub has_transcript: bool,
    pub done: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub number: Option<i32>,
}

/// A sentence to pick words from. Text of a recording: never logged.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KeywordSentence {
    pub id: Uuid,
    pub text: String,
}

/// The sentences of one part with every answer word taken out by `content`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KeywordSource {
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub sentences: Vec<KeywordSentence>,
}

/// Why `content` gave no transcript. The text holds no body and no address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContentError {
    #[error("the section does not exist, is not the user's or was withdrawn")]
    NotFound,
    #[error("the section has no transcript with marks")]
    NoTranscript,
    #[error("content cannot answer now")]
    Unavailable,
}

pub trait Content: Send + Sync {
    /// The transcript of a section for one user; the audio links only when `with_audio`. The
    /// reply holds the text of a recording and signed links: it is never logged.
    fn section_transcript<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
        with_audio: bool,
    ) -> BoxFuture<'a, Result<SectionTranscript, ContentError>>;

    /// The AI lessons of `level` the user has not done, any audio state, oldest first.
    fn candidates<'a>(
        &'a self,
        user_id: Uuid,
        level: u8,
        limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Candidate>, ContentError>>;

    /// Stores a lesson written by AI. `lesson` is the `output` of the compose job, forwarded as
    /// received: it holds the answers, so it is never parsed, logged or kept here. A repeat with
    /// the same `job_id` is safe.
    fn create_ai_section<'a>(
        &'a self,
        user_id: Uuid,
        job_id: Uuid,
        lesson: Value,
    ) -> BoxFuture<'a, Result<(), ContentError>>;

    /// Places where `word` is said in the user's own audio, at most `limit`, in no fixed order.
    /// `content` knows nothing about exams: the caller keeps them out.
    fn word_clips<'a>(
        &'a self,
        user_id: Uuid,
        word: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Clip>, ContentError>>;

    /// The parts `part` (1 to 4) of the learner's Listening sections that can be heard.
    fn listening_parts<'a>(
        &'a self,
        user_id: Uuid,
        part: i32,
    ) -> BoxFuture<'a, Result<Vec<ListeningPart>, ContentError>>;

    /// The sentences of a part to pick words from; `NotFound` when it can no longer be used.
    fn keyword_source<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
        part: i32,
    ) -> BoxFuture<'a, Result<KeywordSource, ContentError>>;
}

/// Used when `CONTENT_URL` is not set: every call says content is unavailable.
pub struct Unconfigured;

impl Content for Unconfigured {
    fn section_transcript<'a>(
        &'a self,
        _user_id: Uuid,
        _section_id: Uuid,
        _with_audio: bool,
    ) -> BoxFuture<'a, Result<SectionTranscript, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }

    fn candidates<'a>(
        &'a self,
        _user_id: Uuid,
        _level: u8,
        _limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Candidate>, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }

    fn create_ai_section<'a>(
        &'a self,
        _user_id: Uuid,
        _job_id: Uuid,
        _lesson: Value,
    ) -> BoxFuture<'a, Result<(), ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }

    fn word_clips<'a>(
        &'a self,
        _user_id: Uuid,
        _word: &'a str,
        _limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Clip>, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }

    fn listening_parts<'a>(
        &'a self,
        _user_id: Uuid,
        _part: i32,
    ) -> BoxFuture<'a, Result<Vec<ListeningPart>, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }

    fn keyword_source<'a>(
        &'a self,
        _user_id: Uuid,
        _section_id: Uuid,
        _part: i32,
    ) -> BoxFuture<'a, Result<KeywordSource, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }
}
