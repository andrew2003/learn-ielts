//! How a bad file of an import is told to the person (F01-R09): a closed code for the fix, so the
//! web can translate it. Pure.

/// How to fix a bad file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// The file is corrupt or unreadable: upload it again.
    UploadAgain,
    /// The virus scan found something: upload a clean copy.
    ScanCleanCopy,
    /// A photo is too small or cannot be decoded.
    RetakePhoto,
    /// The audio could not be turned into text.
    UploadAudioAgain,
    /// A provider is down: use `retry`, not a new file.
    TryLater,
}

impl Fix {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UploadAgain => "UPLOAD_AGAIN",
            Self::ScanCleanCopy => "SCAN_CLEAN_COPY",
            Self::RetakePhoto => "RETAKE_PHOTO",
            Self::UploadAudioAgain => "UPLOAD_AUDIO_AGAIN",
            Self::TryLater => "TRY_LATER",
        }
    }
}

/// Codes of a fault that goes away by itself: no file is to blame.
pub fn is_temporary(code: &str) -> bool {
    matches!(
        code,
        "SANDBOX_UNAVAILABLE"
            | "FILE_TIMEOUT"
            | "PROVIDER_UNAVAILABLE"
            | "PROVIDER_RATE_LIMITED"
            | "PROVIDER_TIMEOUT"
            | "TIMEOUT"
            | "LEASE_EXPIRED"
    )
}

/// Whether a failure says the file itself is bad. A fault that may go away by itself (the job may
/// be asked again, or the code is a temporary one) never names, and so never rejects, a file.
pub fn blames_the_file(code: &str, retryable: bool) -> bool {
    !retryable && !is_temporary(code)
}

/// The fix for a file that failed `step` with `code`. An audio file always has to be uploaded
/// again, because a step that ended cannot be asked to run again.
pub fn fix_of(code: &str, step: &str) -> Fix {
    if step == "transcribed" {
        return Fix::UploadAudioAgain;
    }
    match code {
        "FILE_INFECTED" | "FILE_REJECTED" => Fix::ScanCleanCopy,
        "IMAGE_UNREADABLE" => Fix::RetakePhoto,
        other if is_temporary(other) => Fix::TryLater,
        _ => Fix::UploadAgain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r09_every_fix_is_a_closed_code() {
        let cases = [
            ("FILE_CORRUPT", "paged", "UPLOAD_AGAIN"),
            ("FILE_INFECTED", "paged", "SCAN_CLEAN_COPY"),
            ("FILE_REJECTED", "checked", "SCAN_CLEAN_COPY"),
            ("IMAGE_UNREADABLE", "paged", "RETAKE_PHOTO"),
            ("STT_FAILED", "transcribed", "UPLOAD_AUDIO_AGAIN"),
            ("PROVIDER_UNAVAILABLE", "transcribed", "UPLOAD_AUDIO_AGAIN"),
            ("SANDBOX_UNAVAILABLE", "paged", "TRY_LATER"),
            ("SOMETHING_NEW", "paged", "UPLOAD_AGAIN"),
        ];
        for (code, step, fix) in cases {
            assert_eq!(fix_of(code, step).as_str(), fix, "{code} in {step}");
        }
    }

    #[test]
    fn f01_r09_only_a_lasting_fault_blames_the_file() {
        assert!(blames_the_file("STT_FAILED", false));
        assert!(blames_the_file("FILE_CORRUPT", false));
        assert!(!blames_the_file("STT_FAILED", true));
        assert!(!blames_the_file("PROVIDER_UNAVAILABLE", false));
        assert!(!blames_the_file("SANDBOX_UNAVAILABLE", false));
    }
}
