//! The learning service: the error log, the diagnosis of wrong answers and the practice that
//! follows from them. For now it keeps the grading events of `practice` and the rules that
//! suggest a cause; it serves no routes of its own yet.

pub mod app;
pub mod config;
pub mod diagnosis;
pub mod events;
pub mod startup;
pub mod store;

pub const SERVICE: &str = "learning";
pub const DEFAULT_PORT: u16 = 8084;

/// The service's own migrations (the shared event tables are applied before them).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}
