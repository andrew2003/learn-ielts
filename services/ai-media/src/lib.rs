//! The ai-media service: background jobs, the model adapter and the speech adapter.

pub mod adapters;
pub mod api;
pub mod app;
pub mod config;
pub mod domain;
pub mod handlers;
pub mod lanes;
pub mod night_window_cli;
pub mod profile_cli;
pub mod sandbox;
pub mod scan;
pub mod secret;
pub mod startup;
pub mod store;
pub mod worker;

pub const SERVICE: &str = "ai-media";
pub const DEFAULT_PORT: u16 = 8085;

/// The service's own migrations (the shared event tables are applied before them).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}
