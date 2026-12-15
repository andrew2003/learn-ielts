//! The exam clock. Pure: every time is a parameter, nothing here reads the system clock. The
//! server holds the time; the client's own clock is never used.

use time::{Duration, OffsetDateTime};

use super::rules::{INTERRUPT_COUNT, INTERRUPT_TOTAL_MS};

/// Silence that counts as a lost signal, and the longer silence allowed while the tab is hidden.
pub const SIGNAL_LOST_MS: i64 = 30_000;
pub const SIGNAL_LOST_HIDDEN_MS: i64 = 90_000;
/// Time given to start the audio after the exam starts.
pub const START_GRACE_MS: i64 = 10_000;
/// How long after the deadline the server waits for the client's own last submit before it
/// closes the attempt.
pub const CLOSE_GRACE_MS: i64 = 15_000;
/// A client may call its submit a timeout only this close to the deadline, or later.
pub const CLIENT_TIMEOUT_EARLY_MS: i64 = 3_000;
/// An exam that never left the sound check and shows no sign of life this long is closed.
pub const STALE_SOUND_CHECK_MS: i64 = 3 * 60 * 60 * 1_000;
/// Back-off of a grade that waits for content: 30 s, doubling, at most 10 minutes.
pub const GRADE_BACKOFF_FIRST_MS: i64 = 30_000;
pub const GRADE_BACKOFF_MAX_MS: i64 = 600_000;

fn ms(value: i64) -> Duration {
    Duration::milliseconds(value)
}

/// Milliseconds from `from` to `to`; negative when `to` is earlier.
pub fn millis_between(from: OffsetDateTime, to: OffsetDateTime) -> i64 {
    i64::try_from((to - from).whole_milliseconds()).unwrap_or(i64::MAX)
}

/// The learner is gone: silent for more than 30 s (90 s while the tab is hidden) and not on a
/// purposeful leave.
pub fn signal_lost(
    last_seen: OffsetDateTime,
    tab_hidden: bool,
    left: bool,
    now: OffsetDateTime,
) -> bool {
    let limit = if tab_hidden {
        SIGNAL_LOST_HIDDEN_MS
    } else {
        SIGNAL_LOST_MS
    };
    !left && millis_between(last_seen, now) > limit
}

/// What a pause of `gap_ms` is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Credit {
    /// Milliseconds the clock stops for.
    pub credited_ms: i64,
    /// Part of the gap, or the whole of it, that the budget could not cover.
    pub limit_hit: bool,
}

/// Milliseconds of pause the attempt may still use.
pub fn budget_left_ms(total_ms: i64) -> i64 {
    (i64::from(INTERRUPT_TOTAL_MS) - total_ms).max(0)
}

/// A new interruption may start only while the attempt has pauses and time left.
pub fn may_pause(count: i32, total_ms: i64) -> bool {
    count < INTERRUPT_COUNT && budget_left_ms(total_ms) > 0
}

/// The credit of a pause of `gap_ms` for an attempt that had `count` interruptions before this
/// one and has used `total_ms` of pause.
pub fn plan_interruption(count: i32, total_ms: i64, gap_ms: i64) -> Credit {
    let gap = gap_ms.max(0);
    if !may_pause(count, total_ms) {
        return Credit {
            credited_ms: 0,
            limit_hit: true,
        };
    }
    let left = budget_left_ms(total_ms);
    Credit {
        credited_ms: gap.min(left),
        limit_hit: gap > left,
    }
}

/// When the exam ends if the audio plays to its end: the audio, a short start grace and the
/// review time.
pub fn initial_deadline(
    started: OffsetDateTime,
    audio_total_ms: i64,
    review_ms: i64,
) -> OffsetDateTime {
    started + ms(audio_total_ms.max(0) + START_GRACE_MS + review_ms)
}

/// The audio ended: the review starts now, so the deadline is never later than `now + review`.
pub fn deadline_after_audio(
    deadline: OffsetDateTime,
    now: OffsetDateTime,
    review_ms: i64,
) -> OffsetDateTime {
    deadline.min(now + ms(review_ms))
}

/// Time left. While paused it stays as it was at the start of the pause.
pub fn remaining_ms(
    deadline: OffsetDateTime,
    paused_since: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> i64 {
    // The database keeps microseconds; rounding up keeps the countdown from showing a
    // millisecond less than it really is.
    let nanos = (deadline - paused_since.unwrap_or(now)).whole_nanoseconds();
    let millis = (nanos + 999_999).div_euclid(1_000_000);
    i64::try_from(millis).unwrap_or(i64::MAX).max(0)
}

/// When a pause that nobody ended is ended by the server: the moment its budget runs out.
pub fn forced_resume_at(interrupted_at: OffsetDateTime, total_ms: i64) -> OffsetDateTime {
    interrupted_at + ms(budget_left_ms(total_ms))
}

/// The attempt is closed by time once the deadline and the grace have passed.
pub fn close_due(deadline: OffsetDateTime, now: OffsetDateTime) -> bool {
    millis_between(deadline, now) >= CLOSE_GRACE_MS
}

/// A `timeout` submit of the client is believed only in the last 3 s before the deadline or
/// after it.
pub fn client_timeout_is_believed(deadline: OffsetDateTime, now: OffsetDateTime) -> bool {
    millis_between(now, deadline) <= CLIENT_TIMEOUT_EARLY_MS
}

pub fn sound_check_is_stale(last_seen: OffsetDateTime, now: OffsetDateTime) -> bool {
    millis_between(last_seen, now) > STALE_SOUND_CHECK_MS
}

/// Whether an exam attempt that is not finished still holds its learner's place. The clock task
/// closes one whose time has run out and one whose sound check was abandoned, but a reader must
/// not wait for it.
pub fn exam_is_open(
    state: &str,
    deadline: Option<OffsetDateTime>,
    last_seen: OffsetDateTime,
    now: OffsetDateTime,
) -> bool {
    if deadline.is_some_and(|deadline| close_due(deadline, now)) {
        return false;
    }
    !(matches!(state, "created" | "sound_check") && sound_check_is_stale(last_seen, now))
}

/// The wait before the next try to grade, after `failed` tries.
pub fn grade_backoff_ms(failed: i32) -> i64 {
    let doublings = u32::try_from(failed.saturating_sub(1).clamp(0, 30)).unwrap_or(0);
    GRADE_BACKOFF_FIRST_MS
        .saturating_mul(1_i64 << doublings)
        .min(GRADE_BACKOFF_MAX_MS)
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    const T: OffsetDateTime = datetime!(2026-12-05 10:00:00 UTC);

    fn after(seconds: i64) -> OffsetDateTime {
        T + Duration::seconds(seconds)
    }

    #[test]
    fn f02_r20_thresholds() {
        assert!(!signal_lost(T, false, false, after(29)));
        assert!(!signal_lost(T, false, false, after(30)));
        assert!(signal_lost(T, false, false, after(31)));
        assert!(!signal_lost(T, true, false, after(89)));
        assert!(!signal_lost(T, true, false, after(90)));
        assert!(signal_lost(T, true, false, after(91)));
        assert!(!signal_lost(T, false, true, after(3_600)));
    }

    #[test]
    fn f02_r09_a_pause_is_credited_up_to_the_budget() {
        assert_eq!(
            plan_interruption(0, 0, 180_000),
            Credit {
                credited_ms: 180_000,
                limit_hit: false
            }
        );
        assert_eq!(
            plan_interruption(0, 0, 900_000),
            Credit {
                credited_ms: 600_000,
                limit_hit: true
            }
        );
        assert_eq!(
            plan_interruption(1, 500_000, 180_000),
            Credit {
                credited_ms: 100_000,
                limit_hit: true
            }
        );
        assert_eq!(
            plan_interruption(2, 100_000, 10_000),
            Credit {
                credited_ms: 0,
                limit_hit: true
            }
        );
        assert_eq!(
            plan_interruption(1, 600_000, 10_000),
            Credit {
                credited_ms: 0,
                limit_hit: true
            }
        );
        assert_eq!(plan_interruption(0, 0, -5).credited_ms, 0);
    }

    #[test]
    fn the_deadline_is_audio_plus_grace_plus_review() {
        assert_eq!(
            initial_deadline(T, 600_000, 120_000),
            T + Duration::milliseconds(730_000)
        );
        let deadline = initial_deadline(T, 600_000, 120_000);
        assert_eq!(
            deadline_after_audio(deadline, after(100), 120_000),
            after(220)
        );
        assert_eq!(
            deadline_after_audio(after(150), after(100), 120_000),
            after(150)
        );
    }

    #[test]
    fn remaining_time_stops_while_paused() {
        let deadline = after(1_000);
        assert_eq!(remaining_ms(deadline, None, after(400)), 600_000);
        assert_eq!(
            remaining_ms(deadline, Some(after(300)), after(900)),
            700_000
        );
        assert_eq!(remaining_ms(deadline, None, after(2_000)), 0);
    }

    #[test]
    fn a_pause_nobody_ends_is_ended_when_the_budget_runs_out() {
        assert_eq!(forced_resume_at(T, 0), T + Duration::milliseconds(600_000));
        assert_eq!(
            forced_resume_at(T, 450_000),
            T + Duration::milliseconds(150_000)
        );
    }

    #[test]
    fn closing_waits_for_the_grace() {
        let deadline = after(1_000);
        assert!(!close_due(deadline, after(1_014)));
        assert!(close_due(deadline, after(1_015)));
        assert!(!close_due(deadline, after(500)));
    }

    #[test]
    fn a_client_timeout_is_believed_only_near_the_deadline() {
        let deadline = after(1_000);
        assert!(!client_timeout_is_believed(deadline, after(940)));
        assert!(!client_timeout_is_believed(deadline, after(996)));
        assert!(client_timeout_is_believed(deadline, after(997)));
        assert!(client_timeout_is_believed(deadline, after(1_002)));
    }

    #[test]
    fn f02_r10_a_sound_check_goes_stale_after_three_hours() {
        assert!(!sound_check_is_stale(T, T + Duration::minutes(179)));
        assert!(!sound_check_is_stale(T, T + Duration::hours(3)));
        assert!(sound_check_is_stale(
            T,
            T + Duration::hours(3) + Duration::seconds(1)
        ));
    }

    #[test]
    fn the_grade_back_off_doubles_to_ten_minutes() {
        let steps: Vec<i64> = (1..=7).map(grade_backoff_ms).collect();
        assert_eq!(
            steps,
            [30_000, 60_000, 120_000, 240_000, 480_000, 600_000, 600_000]
        );
        assert_eq!(grade_backoff_ms(0), 30_000);
        assert_eq!(grade_backoff_ms(i32::MAX), 600_000);
    }
}
