//! The identity service: accounts, email code sign-in, sessions, devices and the first admin.

pub mod api;
pub mod app;
pub mod cli;
pub mod config;
pub mod domain;
pub mod events;
pub mod keys;
pub mod mail;
pub mod maintenance;
pub mod startup;
pub mod store;

pub const SERVICE: &str = "identity";
pub const DEFAULT_PORT: u16 = 8081;

/// The service's own migrations (the shared event tables are applied before them).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}
