//! What happens to a job after a failed attempt. When the provider is out, a job that only helps
//! moves to the tested fallback; a grading job waits, because another model would give other
//! bands.

use std::time::Duration;

use super::codes::{JobCode, JobError};
use super::flow::is_grading;

const MINUTE: u64 = 60;
/// Waits of a grading job; the last one repeats.
const GRADING_WAITS: [Duration; 4] = [
    Duration::from_secs(MINUTE),
    Duration::from_secs(5 * MINUTE),
    Duration::from_secs(15 * MINUTE),
    Duration::from_secs(30 * MINUTE),
];
/// A grading job older than this fails.
pub const GRADING_WAIT_LIMIT: Duration = Duration::from_secs(7 * 24 * 60 * MINUTE);

/// The provider did not answer, or would not.
pub const fn is_outage(code: JobCode) -> bool {
    matches!(
        code,
        JobCode::ProviderUnavailable
            | JobCode::ProviderRateLimited
            | JobCode::ProviderTimeout
            | JobCode::ProviderRejected
    )
}

#[derive(Debug, Clone, Copy)]
pub struct Failure<'a> {
    pub kind: &'a str,
    pub error: JobError,
    pub attempt: i32,
    pub max_attempts: i32,
    pub has_fallback: bool,
    pub uses_fallback: bool,
    /// How many times this job already waited for its provider.
    pub waits: i32,
    /// Since the job was accepted.
    pub age: Duration,
    /// The wait before an ordinary retry.
    pub retry_delay: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterFailure {
    Retry(Duration),
    /// At once, with the fallback profile; this costs no attempt.
    SwitchToFallback,
    /// Waiting costs no attempt.
    Wait(Duration),
    Fail,
}

pub fn after_failure(failure: &Failure<'_>) -> AfterFailure {
    if is_outage(failure.error.code) {
        if is_grading(failure.kind) {
            return grading(failure);
        }
        if failure.has_fallback && !failure.uses_fallback {
            return AfterFailure::SwitchToFallback;
        }
    }
    if failure.error.retryable && failure.attempt < failure.max_attempts {
        AfterFailure::Retry(failure.retry_delay)
    } else {
        AfterFailure::Fail
    }
}

fn grading(failure: &Failure<'_>) -> AfterFailure {
    if failure.age >= GRADING_WAIT_LIMIT {
        return AfterFailure::Fail;
    }
    let index = usize::try_from(failure.waits).unwrap_or(0);
    let step = GRADING_WAITS[index.min(GRADING_WAITS.len() - 1)];
    AfterFailure::Wait(step.max(failure.error.retry_after.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(kind: &'static str, code: JobCode) -> Failure<'static> {
        Failure {
            kind,
            error: JobError::retryable(code),
            attempt: 1,
            max_attempts: 3,
            has_fallback: true,
            uses_fallback: false,
            waits: 0,
            age: Duration::ZERO,
            retry_delay: Duration::from_secs(5),
        }
    }

    #[test]
    fn f14_r03_only_an_outage_moves_a_job() {
        for code in JobCode::ALL {
            let outage = is_outage(code);
            let assist = after_failure(&failure("vocab.autofill", code));
            assert_eq!(assist == AfterFailure::SwitchToFallback, outage, "{code:?}");
            let graded = after_failure(&failure("grade.speaking", code));
            assert_eq!(matches!(graded, AfterFailure::Wait(_)), outage, "{code:?}");
        }
    }

    #[test]
    fn f14_r03_a_job_on_the_fallback_retries_and_then_fails() {
        let mut job = failure("vocab.autofill", JobCode::ProviderUnavailable);
        job.uses_fallback = true;
        assert_eq!(
            after_failure(&job),
            AfterFailure::Retry(Duration::from_secs(5))
        );
        job.attempt = 3;
        assert_eq!(after_failure(&job), AfterFailure::Fail);
    }

    #[test]
    fn f14_r03_a_grading_job_waits_longer_each_time_and_gives_up_after_seven_days() {
        let mut job = failure("grade.writing", JobCode::ProviderTimeout);
        for (waits, minutes) in [(0, 1), (1, 5), (2, 15), (3, 30), (300, 30)] {
            job.waits = waits;
            assert_eq!(
                after_failure(&job),
                AfterFailure::Wait(Duration::from_secs(minutes * MINUTE))
            );
        }
        job.age = GRADING_WAIT_LIMIT;
        assert_eq!(after_failure(&job), AfterFailure::Fail);
    }
}
