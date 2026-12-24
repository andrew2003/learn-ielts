//! SQL. Every query on a learner's rows carries `user_id`, so another person's row is the same
//! as one that does not exist.

pub mod activity;
pub mod attempt_progress;
pub mod autofill;
pub mod card_audio;
pub mod cards;
pub mod collocations;
pub mod correct_answers;
pub mod counted;
pub mod daily;
pub mod decks;
pub mod diagnoses;
pub mod dictation;
pub mod dictionary;
pub mod error_instances;
pub mod error_words;
pub mod fsrs_params;
pub mod graded_events;
pub mod grammar;
pub mod grammar_errors;
pub mod grammar_order;
pub mod grammar_placement;
pub mod grammar_reports;
pub mod grammar_sessions;
pub mod guided;
pub mod idempotency;
pub mod imports;
pub mod listening;
pub mod notifications;
pub mod patterns;
pub mod profiles;
pub mod progress;
pub mod queue;
pub mod reviews;
pub mod sentence_checks;
pub mod stats;
pub mod study_days;
pub mod study_plans;
pub mod suggestions;
pub mod sync;
pub mod translations;
pub mod zone;

/// What can go wrong in a store function.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// A stored value is not one the code knows: a row changed by hand or a newer version wrote it.
    #[error("a stored value is not readable")]
    Corrupt,
}
