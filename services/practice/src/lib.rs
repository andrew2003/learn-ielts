//! The practice service: exam attempts, their state machine, the single writer lease and the
//! answers a learner saves while sitting an exam.

pub mod api;
pub mod app;
pub mod clock;
pub mod config;
pub mod content;
pub mod domain;
pub mod events;
pub mod grading;
pub mod regrade;
pub mod replay;
pub mod scoring;
pub mod startup;
pub mod store;

pub const SERVICE: &str = "practice";
pub const DEFAULT_PORT: u16 = 8083;

/// The service's own migrations (the shared event tables are applied before them).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}
