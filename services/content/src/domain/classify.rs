//! Classifying a finished Listening test (F01-R10): what is asked of ai-media, the bounds of the
//! material it reads and the key of the ask. Pure.

use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const KIND: &str = "import.classify";
pub const SCHEMA: &str = "classify@1";
pub const PURPOSE: &str = "classify";
pub const SKILL: &str = "listening";
pub const RESOURCE: &str = "version";

pub const MAX_PARTS: usize = 4;
pub const MAX_GROUPS: usize = 40;
pub const MAX_SENTENCES_PER_PART: usize = 200;
pub const MAX_TEXT_CHARS: usize = 600;
pub const MAX_SAMPLES: usize = 3;

pub const CODE_TIMEOUT: &str = "TIMEOUT";
pub const CODE_NEEDS_CHECK: &str = "NEEDS_CHECK";
pub const CODE_INTERNAL: &str = "INTERNAL";

/// `classify:<version_id>`: asking twice for the same version gives the same job.
pub fn dedupe_key(version_id: Uuid) -> String {
    format!("classify:{version_id}")
}

/// A key made from the row, so a crash between the ask and the answer repeats the same ask.
pub fn idempotency_key(row_id: Uuid) -> Uuid {
    let mut hasher = Sha256::new();
    hasher.update(KIND.as_bytes());
    hasher.update([0]);
    hasher.update(row_id.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

/// At most `MAX_TEXT_CHARS` characters.
pub fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r10_the_key_of_an_ask_depends_on_the_row_only() {
        let row = Uuid::now_v7();
        assert_eq!(idempotency_key(row), idempotency_key(row));
        assert_ne!(idempotency_key(row), idempotency_key(Uuid::now_v7()));
        assert_eq!(
            dedupe_key(Uuid::nil()),
            "classify:00000000-0000-0000-0000-000000000000"
        );
    }

    #[test]
    fn f01_r10_long_text_is_cut() {
        assert_eq!(cut(&"é".repeat(700)).chars().count(), MAX_TEXT_CHARS);
        assert_eq!(cut("short"), "short");
    }
}
