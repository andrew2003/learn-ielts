//! The calls this service makes to `content`: the snapshot of a section and the answers of a
//! version. The attempt code talks
//! to the [`Content`] trait, so a test can script the answers.

use futures_util::future::BoxFuture;
use serde_json::Value;
use uuid::Uuid;

pub mod fake;
pub mod http;

/// Why `content` gave no snapshot. The text holds no body of an answer and no address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContentError {
    #[error("the section does not exist or is not the user's")]
    NotFound,
    #[error("the test was withdrawn")]
    Withdrawn,
    /// The section cannot be an exam; one code per reason.
    #[error("the section cannot be taken as an exam")]
    NotAllowed(Vec<String>),
    #[error("content cannot answer now")]
    Unavailable,
}

pub trait Content: Send + Sync {
    /// The raw answer of `content`. It is read into the closed snapshot shape by the caller;
    /// nothing outside that shape is ever kept.
    fn snapshot<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>>;

    /// The raw effective answers of a version for one user (to grade). Read into
    /// `domain::answers::VersionAnswers` by the caller. The reply holds the keys of an exam: it is
    /// never logged.
    fn answers<'a>(
        &'a self,
        user_id: Uuid,
        version_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>>;
}

/// Used when `CONTENT_URL` is not set: every call says content is unavailable.
pub struct Unconfigured;

impl Content for Unconfigured {
    fn snapshot<'a>(
        &'a self,
        _user_id: Uuid,
        _section_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }

    fn answers<'a>(
        &'a self,
        _user_id: Uuid,
        _version_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>> {
        Box::pin(async { Err(ContentError::Unavailable) })
    }
}
