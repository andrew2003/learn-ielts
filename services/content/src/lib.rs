//! The content service: the exam library, resumable uploads and the import state machine.

pub mod ai_media;
pub mod api;
pub mod app;
pub mod config;
pub mod domain;
pub mod driver;
pub mod seed_cli;
pub mod startup;
pub mod store;

pub const SERVICE: &str = "content";
pub const DEFAULT_PORT: u16 = 8082;

/// The service's own migrations (the shared event tables are applied before them).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}
