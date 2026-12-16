//! The one rule for what counts as an error (F09-R05). Statistics and error patterns build their
//! queries from this fragment; nothing else decides what counts.
//!
//! A counted error is not removed by a regrade, not left out for one of the five reasons
//! (`DISPUTED`, `AI_UNREVIEWED`, `INTERRUPTED_BLANK`, `POOR_AUDIO`, `REPORTED_WRONG`; `GUESSED` is
//! one more) and not disputed by the learner.

/// The condition on the columns of `error_instances`, as a string literal for `concat!`.
#[macro_export]
macro_rules! counted_sql {
    () => {
        "(removed_at IS NULL AND excluded_reason IS NULL AND disputed_at IS NULL)"
    };
}

/// The same condition for code that is not building a query.
pub const COUNTED: &str = counted_sql!();
