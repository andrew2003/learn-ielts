//! The learning service: the error log, the diagnosis of wrong answers and the practice that
//! follows from them. It keeps the grading events of `practice`, the rules that suggest a
//! cause, and serves the transcript of a Listening section to the learner.

pub mod activity;
pub mod ai_media;
pub mod api;
pub mod app;
pub mod apply;
pub mod autofill;
pub mod card_audio;
pub mod cards;
pub mod collocation_source;
pub mod config;
pub mod content;
pub mod diagnose_api;
pub mod diagnosis;
pub mod dictation;
pub mod dictionary;
pub mod error_words;
pub mod errors;
pub mod events;
pub mod export;
pub mod fsrs_fit;
pub mod grammar;
pub mod guided;
pub mod http;
pub mod identity;
pub mod importer;
pub mod level;
pub mod lock;
pub mod notify;
pub mod patterns;
pub mod planner;
pub mod practice;
pub mod progress;
pub mod sentence_checks;
pub mod speller;
pub mod startup;
pub mod stats;
pub mod store;
pub mod study;
pub mod suggest;
pub mod suggestions;
pub mod sync;
pub mod system_decks;
pub mod vocab;
pub mod wordbook;

pub const SERVICE: &str = "learning";
pub const DEFAULT_PORT: u16 = 8084;

/// The service's own migrations (the shared event tables are applied before them).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}
