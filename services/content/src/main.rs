use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use common::error::StartupError;
use common::events::{Outbox, SystemClock, UuidV7Generator};
use content::app::{AppState, router};
use content::config::{Config, resolve_internal_key, resolve_s3};
use content::store::objects::S3Store;
use content::{DEFAULT_PORT, SERVICE, startup};

fn main() -> ExitCode {
    common::server::run_with(SERVICE, DEFAULT_PORT, start)
}

async fn start(bound: SocketAddr) -> Result<axum::Router, StartupError> {
    let fail = |message: String| StartupError::Start(message);
    let mut config = Config::from_env().map_err(|error| fail(error.to_string()))?;
    let internal_key =
        resolve_internal_key(&mut config, bound).map_err(|error| fail(error.to_string()))?;
    let s3 = resolve_s3(&config.s3).map_err(|error| fail(error.to_string()))?;
    let pool = startup::open_database(&config)
        .await
        .map_err(|error| fail(error.to_string()))?;
    let clock = Arc::new(SystemClock);
    let ids = Arc::new(UuidV7Generator);
    match config.nats_url.clone() {
        Some(url) => {
            startup::spawn_event_relay(pool.clone(), url, clock.clone());
        }
        None => tracing::warn!("NATS_URL is not set: events stay in the outbox"),
    }
    let state = AppState {
        pool,
        clock: clock.clone(),
        ids: ids.clone(),
        internal_key,
        outbox: Outbox::with_sources(common::db::Service::Content, clock, ids),
        objects: Arc::new(S3Store::new(&s3)),
        part_size_bytes: config.part_size_bytes,
    };
    Ok(router(Arc::new(state)))
}
