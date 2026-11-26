//! Rules for the six-digit sign-in code. Pure: no database, clock or randomness of its own.

use super::random::RandomSource;

pub const CODE_LEN: usize = 6;
pub const CODE_TTL_SECS: i64 = 600;
pub const RESEND_AFTER_SECS: i64 = 60;
pub const MAX_ATTEMPTS: i32 = 5;
pub const HOURLY_LIMIT: i64 = 5;
pub const HOUR_SECS: i64 = 3600;

const CODE_SPACE: u32 = 1_000_000;
/// Largest multiple of `CODE_SPACE` that fits in a `u32`; draws at or above it are thrown away
/// so every code is equally likely (no modulo bias).
const ACCEPT_BELOW: u32 = (u32::MAX / CODE_SPACE) * CODE_SPACE;
const MAX_DRAWS: usize = 64;

/// A code of `CODE_LEN` digits, or `None` when the source cannot deliver.
pub fn generate_code(random: &dyn RandomSource) -> Option<String> {
    for _ in 0..MAX_DRAWS {
        let mut bytes = [0u8; 4];
        if !random.fill(&mut bytes) {
            return None;
        }
        let draw = u32::from_be_bytes(bytes);
        if draw < ACCEPT_BELOW {
            return Some(format!("{:0width$}", draw % CODE_SPACE, width = CODE_LEN));
        }
    }
    None
}

pub fn is_code_format(text: &str) -> bool {
    text.len() == CODE_LEN && text.bytes().all(|b| b.is_ascii_digit())
}

/// What the store knows about the earlier challenges of one email, in the last hour. Challenges
/// whose mail could not be sent are not part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendHistory {
    /// Seconds since the newest challenge, if there is one in the last hour.
    pub newest_age_secs: Option<i64>,
    pub count_last_hour: i64,
    /// Seconds since the `HOURLY_LIMIT`-th newest challenge, when there are that many.
    pub limit_marker_age_secs: Option<i64>,
}

/// `Err(seconds)` is the `Retry-After` value.
pub fn check_send_allowed(history: &SendHistory) -> Result<(), i64> {
    if let Some(age) = history.newest_age_secs
        && age < RESEND_AFTER_SECS
    {
        return Err((RESEND_AFTER_SECS - age).max(1));
    }
    if history.count_last_hour >= HOURLY_LIMIT {
        let age = history.limit_marker_age_secs.unwrap_or(0);
        return Err((HOUR_SECS - age).max(1));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryOutcome {
    /// This was the last allowed try and it failed: the challenge is canceled.
    Locked,
    Wrong,
}

/// What a wrong code means after the store counted it.
pub fn wrong_try(attempts_after: i32) -> TryOutcome {
    if attempts_after >= MAX_ATTEMPTS {
        TryOutcome::Locked
    } else {
        TryOutcome::Wrong
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct Scripted(Mutex<Vec<[u8; 4]>>);

    impl RandomSource for Scripted {
        fn fill(&self, buffer: &mut [u8]) -> bool {
            let Ok(mut queue) = self.0.lock() else {
                return false;
            };
            match queue.pop() {
                Some(next) if buffer.len() == 4 => {
                    buffer.copy_from_slice(&next);
                    true
                }
                _ => false,
            }
        }
    }

    fn scripted(draws: &[u32]) -> Scripted {
        let mut bytes: Vec<[u8; 4]> = draws.iter().map(|d| d.to_be_bytes()).collect();
        bytes.reverse();
        Scripted(Mutex::new(bytes))
    }

    #[test]
    fn code_is_six_digits_with_leading_zeros() {
        for (draw, expected) in [
            (0, "000000"),
            (7, "000007"),
            (123_456, "123456"),
            (1_000_042, "000042"),
        ] {
            assert_eq!(generate_code(&scripted(&[draw])).as_deref(), Some(expected));
        }
    }

    #[test]
    fn biased_draws_are_thrown_away() {
        assert_eq!(ACCEPT_BELOW, 4_294_000_000);
        let source = scripted(&[u32::MAX, ACCEPT_BELOW, ACCEPT_BELOW - 1]);
        assert_eq!(generate_code(&source).as_deref(), Some("999999"));
    }

    #[test]
    fn exhausted_source_gives_no_code() {
        assert_eq!(generate_code(&scripted(&[])), None);
        assert_eq!(generate_code(&scripted(&[u32::MAX; 3])), None);
    }

    #[test]
    fn code_format() {
        assert!(is_code_format("004217"));
        for bad in ["", "12345", "1234567", "12345a", " 12345", "١٢٣٤٥٦"] {
            assert!(!is_code_format(bad), "{bad}");
        }
    }

    #[test]
    fn send_rules() {
        let history = |newest, count, marker| SendHistory {
            newest_age_secs: newest,
            count_last_hour: count,
            limit_marker_age_secs: marker,
        };
        assert_eq!(check_send_allowed(&history(None, 0, None)), Ok(()));
        assert_eq!(check_send_allowed(&history(Some(60), 1, None)), Ok(()));
        assert_eq!(check_send_allowed(&history(Some(59), 1, None)), Err(1));
        assert_eq!(check_send_allowed(&history(Some(0), 1, None)), Err(60));
        assert_eq!(check_send_allowed(&history(Some(100), 4, None)), Ok(()));
        assert_eq!(
            check_send_allowed(&history(Some(100), 5, Some(3000))),
            Err(600)
        );
        assert_eq!(
            check_send_allowed(&history(Some(10), 5, Some(3500))),
            Err(50)
        );
    }

    #[test]
    fn fifth_wrong_try_locks() {
        let table = [
            (1, TryOutcome::Wrong),
            (4, TryOutcome::Wrong),
            (5, TryOutcome::Locked),
        ];
        for (attempts, expected) in table {
            assert_eq!(wrong_try(attempts), expected);
        }
    }
}
