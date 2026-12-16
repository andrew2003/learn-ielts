//! The Listening level (F10-R01): 1 to 4, from a three-question self-check or a skip. Pure.

use time::{Date, Duration, OffsetDateTime};

pub const DEFAULT_LEVEL: u8 = 1;
pub const MAX_LEVEL: u8 = 4;
/// Requests for an AI lesson per learner and UTC day.
pub const MAX_REQUESTS_PER_DAY: i64 = 3;
/// A failed request waits this long before the learner may ask for another.
pub const FAILED_WAIT: Duration = Duration::hours(1);
/// A request still in flight after this long is given up.
pub const REQUEST_LIFETIME: Duration = Duration::minutes(30);
/// A request that has no job yet after this long was left by a call that died.
pub const JOB_GRACE: Duration = Duration::minutes(2);
/// Fewer lessons than this (any audio) and the service asks for another.
pub const MIN_LESSONS: usize = 2;
pub const ACCENTS: [&str; 3] = ["british", "american", "australian"];

/// How well the learner follows one kind of talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Partly,
    No,
}

impl Answer {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "yes" => Some(Self::Yes),
            "partly" => Some(Self::Partly),
            "no" => Some(Self::No),
            _ => None,
        }
    }
}

/// 1 plus the number of `yes` answers counted from step 1 until the first answer that is not
/// `yes`. `answers` are in step order.
pub fn from_answers(answers: &[Answer]) -> u8 {
    let yes = answers
        .iter()
        .take_while(|answer| **answer == Answer::Yes)
        .count();
    let level = DEFAULT_LEVEL.saturating_add(u8::try_from(yes).unwrap_or(MAX_LEVEL));
    level.min(MAX_LEVEL)
}

/// The accent of the next request: british, american, australian, by the requests so far.
pub fn accent_for(earlier_requests: i64) -> &'static str {
    let index = usize::try_from(earlier_requests.max(0)).unwrap_or(0) % ACCENTS.len();
    ACCENTS.get(index).copied().unwrap_or(ACCENTS[0])
}

/// The start of the UTC day of `now` (the day of the request limit).
pub fn day_start(now: OffsetDateTime) -> OffsetDateTime {
    let day: Date = now.date();
    day.midnight().assume_utc()
}

/// Whether a request in flight must be given up.
pub fn is_stale(created_at: OffsetDateTime, has_job: bool, now: OffsetDateTime) -> bool {
    let age = now - created_at;
    age > REQUEST_LIFETIME || (!has_job && age > JOB_GRACE)
}

#[cfg(test)]
mod tests {
    use super::Answer::{No, Partly, Yes};
    use super::*;

    #[test]
    fn f10_r01_placement_maps_answers_to_levels() {
        let cases: [(&[Answer], u8); 8] = [
            (&[Yes, Yes, Yes], 4),
            (&[Yes, Yes, Partly], 3),
            (&[Yes, Partly, Yes], 2),
            (&[No, Yes, Yes], 1),
            (&[Partly, Partly, Partly], 1),
            (&[Yes, No, No], 2),
            (&[No, No, No], 1),
            (&[], 1),
        ];
        for (answers, level) in cases {
            assert_eq!(from_answers(answers), level, "{answers:?}");
        }
    }

    #[test]
    fn f03_r04_accents_rotate() {
        let accents: Vec<&str> = (0..5).map(accent_for).collect();
        assert_eq!(
            accents,
            ["british", "american", "australian", "british", "american"]
        );
        assert_eq!(accent_for(-1), "british");
    }

    #[test]
    fn f03_r04_stale_requests() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(10);
        assert!(!is_stale(now - Duration::minutes(1), false, now));
        assert!(is_stale(now - Duration::minutes(3), false, now));
        assert!(!is_stale(now - Duration::minutes(3), true, now));
        assert!(!is_stale(now - Duration::minutes(30), true, now));
        assert!(is_stale(now - Duration::minutes(31), true, now));
    }
}
