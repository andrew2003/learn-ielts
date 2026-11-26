//! The API gateway: the only door of the app.

pub mod api;
pub mod app;
pub mod auth;
pub mod config;
pub mod domain;
pub mod events;
pub mod upstream;

pub use app::{App, AppState, Deps, build_app};
pub use config::Config;

pub const SERVICE: &str = "gateway";
pub const DEFAULT_PORT: u16 = 8080;
