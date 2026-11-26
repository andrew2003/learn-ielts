//! One Postgres schema and one account per service, and the migration mould.

mod migrate;
mod pool;
mod provision;
mod service;

pub mod lint;

pub use migrate::{MigrationError, run_migrations, run_service_migrations, shared_migrator};
pub use pool::{ConnectError, connect, connect_with};
pub use provision::{ProvisionError, ProvisionRequest, ServiceCredential, provision};
pub use service::Service;
