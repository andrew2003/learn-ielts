//! Exam rules of this service. They are fixed here, not read from the content snapshot.

use serde::Serialize;

/// The exam audio is played once; there is no replay.
pub const REPLAY: bool = false;
/// Review time after the audio ends, in milliseconds.
pub const REVIEW_MS: i32 = 120_000;
/// How many interruptions are allowed, and how long they may last in total.
pub const INTERRUPT_COUNT: i32 = 2;
pub const INTERRUPT_TOTAL_MS: i32 = 600_000;

/// A client clock this far ahead of the server clock is believed to be wrong, and the answer is
/// refused.
pub const FUTURE_TOLERANCE_MS: i64 = 300_000;

/// After this long without a sign of life the other device may be gone (a hint only).
pub const LEASE_GONE_AFTER_MS: i64 = 60_000;

/// Number of questions in a Listening exam.
pub const LISTENING_QUESTIONS: u32 = 40;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct InterruptLimit {
    pub count: i32,
    pub total_ms: i32,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Rules {
    pub replay: bool,
    pub review_ms: i32,
    pub interrupt_limit: InterruptLimit,
}

pub const RULES: Rules = Rules {
    replay: REPLAY,
    review_ms: REVIEW_MS,
    interrupt_limit: InterruptLimit {
        count: INTERRUPT_COUNT,
        total_ms: INTERRUPT_TOTAL_MS,
    },
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_serialise_as_the_contract_says() {
        assert_eq!(
            serde_json::to_value(RULES).unwrap(),
            serde_json::json!({
                "replay": false,
                "review_ms": 120000,
                "interrupt_limit": {"count": 2, "total_ms": 600000}
            })
        );
    }
}
