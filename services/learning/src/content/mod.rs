//! The calls this service makes to `content`. The code talks to the [`Content`] trait, so a
//! test can script the answers.

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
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
}
