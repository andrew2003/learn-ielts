use std::str::FromStr;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use super::Service;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_CONNECTIONS: u32 = 10;

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("database URL is not valid: {0}")]
    InvalidUrl(sqlx::Error),
    #[error("cannot connect to the database: {0}")]
    Connect(sqlx::Error),
    #[error("connecting to the database timed out")]
    TimedOut,
}

/// `url` carries the service's own account. Every connection of the pool searches only the
/// service's schema, never `public`.
pub async fn connect(url: &str, service: Service) -> Result<PgPool, ConnectError> {
    let options = PgConnectOptions::from_str(url).map_err(ConnectError::InvalidUrl)?;
    connect_with(options, service).await
}

pub async fn connect_with(
    options: PgConnectOptions,
    service: Service,
) -> Result<PgPool, ConnectError> {
    let options = options.options([("search_path", service.schema())]);
    let connecting = PgPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect_with(options);
    match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
        Ok(Ok(pool)) => Ok(pool),
        Ok(Err(error)) => Err(ConnectError::Connect(error)),
        Err(_) => Err(ConnectError::TimedOut),
    }
}
