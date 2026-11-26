//! Cleaning of rows that are past their keeping time, every ten minutes.

use std::sync::Arc;
use std::time::Duration;

use common::events::Clock;
use sqlx::PgPool;

use crate::store::maintenance::{Deleted, run};

pub const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// One pass. A plain function, so a test can call it with a fixed clock.
pub async fn run_once(pool: &PgPool, clock: &dyn Clock) -> Result<Deleted, sqlx::Error> {
    run(pool, clock.now()).await
}

pub fn spawn(pool: PgPool, clock: Arc<dyn Clock>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(MAINTENANCE_INTERVAL);
        loop {
            ticker.tick().await;
            match run_once(&pool, clock.as_ref()).await {
                Ok(deleted) => tracing::info!(?deleted, "maintenance finished"),
                Err(error) => tracing::warn!(error = %error, "maintenance failed"),
            }
        }
    })
}
