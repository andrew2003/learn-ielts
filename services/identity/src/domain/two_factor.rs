//! Rules of the second sign-in factor: how many wrong codes are forgiven, and what a recovery
//! code looks like.

use time::{Duration, OffsetDateTime};

use super::totp::base32;

pub const MAX_WRONG_CODES: i32 = 5;
pub const WRONG_CODE_WINDOW_SECS: i64 = 600;
pub const LOCK_SECS: i64 = 600;
pub const RECOVERY_CODE_COUNT: usize = 10;
/// Random bytes that give one recovery code.
pub const RECOVERY_CODE_BYTES: usize = 8;
const RECOVERY_CODE_CHARS: usize = 12;
const RECOVERY_GROUP_CHARS: usize = 4;

/// The wrong codes of one person, counted for codes and recovery codes together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Failures {
    pub count: i32,
    pub since: Option<OffsetDateTime>,
    pub locked_until: Option<OffsetDateTime>,
}

impl Failures {
    /// Seconds still to wait, or `None` when a code may be tried.
    pub fn wait_secs(&self, now: OffsetDateTime) -> Option<u64> {
        let left = self.locked_until? - now;
        let seconds = left.whole_seconds() + i64::from(left.subsec_nanoseconds() > 0);
        u64::try_from(seconds).ok().filter(|seconds| *seconds > 0)
    }

    /// The state after one more wrong code.
    #[must_use]
    pub fn after_wrong_code(self, now: OffsetDateTime) -> Self {
        let window = Duration::seconds(WRONG_CODE_WINDOW_SECS);
        let (count, since) = match self.since {
            Some(since) if now - since < window => (self.count + 1, since),
            _ => (1, now),
        };
        if count >= MAX_WRONG_CODES {
            Self {
                count: 0,
                since: None,
                locked_until: Some(now + Duration::seconds(LOCK_SECS)),
            }
        } else {
            Self {
                count,
                since: Some(since),
                locked_until: None,
            }
        }
    }
}

/// `xxxx-xxxx-xxxx`, 60 random bits.
pub fn recovery_code(random: [u8; RECOVERY_CODE_BYTES]) -> String {
    let letters: Vec<char> = base32(&random)
        .to_ascii_lowercase()
        .chars()
        .take(RECOVERY_CODE_CHARS)
        .collect();
    letters
        .chunks(RECOVERY_GROUP_CHARS)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// The form that is hashed: what a person types, without dashes, spaces or capitals.
pub fn normalize_recovery_code(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .collect::<String>()
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + seconds).unwrap()
    }

    #[test]
    fn f14_r07_the_fifth_wrong_code_locks() {
        let mut failures = Failures::default();
        for second in 0..4 {
            failures = failures.after_wrong_code(at(second));
            assert_eq!(failures.wait_secs(at(second)), None);
        }
        failures = failures.after_wrong_code(at(4));
        assert_eq!(failures.wait_secs(at(4)), Some(600));
        assert_eq!(failures.wait_secs(at(603)), Some(1));
        assert_eq!(failures.wait_secs(at(604)), None);
    }

    #[test]
    fn f14_r07_wrong_codes_are_forgotten_after_ten_minutes() {
        let mut failures = Failures::default();
        for _ in 0..4 {
            failures = failures.after_wrong_code(at(0));
        }
        failures = failures.after_wrong_code(at(600));
        assert_eq!(failures.count, 1);
        assert_eq!(failures.wait_secs(at(600)), None);
    }

    #[test]
    fn recovery_codes_are_read_loosely() {
        let code = recovery_code([0xff; RECOVERY_CODE_BYTES]);
        assert_eq!(code, "7777-7777-7777");
        assert_eq!(normalize_recovery_code(" ABCD efgh-ijkl "), "abcdefghijkl");
    }
}
