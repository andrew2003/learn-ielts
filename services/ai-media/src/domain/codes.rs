//! Why a job attempt failed. The list is fixed: a handler cannot invent a code, and no code
//! carries text from a provider.

use std::time::Duration;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JobCode {
    ProviderUnavailable,
    ProviderRateLimited,
    ProviderTimeout,
    ProviderRejected,
    ProviderBadReply,
    InputInvalid,
    InputTooLarge,
    SttFailed,
    SttTimeout,
    AudioNotFound,
    Cancelled,
    LeaseExpired,
    FileCorrupt,
    FileInfected,
    FileTimeout,
    ImageUnreadable,
    SandboxUnavailable,
    Internal,
}

impl JobCode {
    pub const ALL: [JobCode; 18] = [
        Self::ProviderUnavailable,
        Self::ProviderRateLimited,
        Self::ProviderTimeout,
        Self::ProviderRejected,
        Self::ProviderBadReply,
        Self::InputInvalid,
        Self::InputTooLarge,
        Self::SttFailed,
        Self::SttTimeout,
        Self::AudioNotFound,
        Self::Cancelled,
        Self::LeaseExpired,
        Self::FileCorrupt,
        Self::FileInfected,
        Self::FileTimeout,
        Self::ImageUnreadable,
        Self::SandboxUnavailable,
        Self::Internal,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProviderUnavailable => "PROVIDER_UNAVAILABLE",
            Self::ProviderRateLimited => "PROVIDER_RATE_LIMITED",
            Self::ProviderTimeout => "PROVIDER_TIMEOUT",
            Self::ProviderRejected => "PROVIDER_REJECTED",
            Self::ProviderBadReply => "PROVIDER_BAD_REPLY",
            Self::InputInvalid => "INPUT_INVALID",
            Self::InputTooLarge => "INPUT_TOO_LARGE",
            Self::SttFailed => "STT_FAILED",
            Self::SttTimeout => "STT_TIMEOUT",
            Self::AudioNotFound => "AUDIO_NOT_FOUND",
            Self::Cancelled => "CANCELLED",
            Self::LeaseExpired => "LEASE_EXPIRED",
            Self::FileCorrupt => "FILE_CORRUPT",
            Self::FileInfected => "FILE_INFECTED",
            Self::FileTimeout => "FILE_TIMEOUT",
            Self::ImageUnreadable => "IMAGE_UNREADABLE",
            Self::SandboxUnavailable => "SANDBOX_UNAVAILABLE",
            Self::Internal => "INTERNAL",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.as_str() == text)
    }
}

/// A failed attempt: a code from the fixed list and whether another attempt may help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobError {
    pub code: JobCode,
    pub retryable: bool,
    /// What the provider asked for before the next try, when it said so.
    pub retry_after: Option<Duration>,
}

impl JobError {
    pub const fn new(code: JobCode, retryable: bool) -> Self {
        Self {
            code,
            retryable,
            retry_after: None,
        }
    }

    pub const fn retryable(code: JobCode) -> Self {
        Self::new(code, true)
    }

    pub const fn permanent(code: JobCode) -> Self {
        Self::new(code, false)
    }

    #[must_use]
    pub const fn after(mut self, delay: Duration) -> Self {
        self.retry_after = Some(delay);
        self
    }
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code.as_str())
    }
}

impl std::error::Error for JobError {}

/// An error of a provider adapter is a job error: code and retry flag only.
pub type ProviderError = JobError;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_match_the_contract_list() {
        for code in JobCode::ALL {
            assert_eq!(JobCode::parse(code.as_str()), Some(code));
            assert_eq!(
                serde_json::to_value(code)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned)),
                Some(code.as_str().to_owned())
            );
        }
        assert_eq!(JobCode::parse("MADE_UP"), None);
    }

    #[test]
    fn f01_r29_file_codes_are_in_the_list() {
        for name in [
            "FILE_CORRUPT",
            "FILE_INFECTED",
            "FILE_TIMEOUT",
            "IMAGE_UNREADABLE",
            "SANDBOX_UNAVAILABLE",
        ] {
            assert!(JobCode::parse(name).is_some(), "{name}");
        }
    }
}
