use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use common::error::StartupError;
use common::events::{SystemClock, UuidV7Generator};
use learning::app::{AppState, router};
use learning::config::{Config, resolve_internal_key};
use learning::{DEFAULT_PORT, SERVICE, startup};

fn main() -> ExitCode {
    common::server::run_with(SERVICE, DEFAULT_PORT, start)
}

async fn start(bound: SocketAddr) -> Result<axum::Router, StartupError> {
    let fail = |message: String| StartupError::Start(message);
    let mut config = Config::from_env().map_err(|error| fail(error.to_string()))?;
    let internal_key =
        resolve_internal_key(&mut config, bound).map_err(|error| fail(error.to_string()))?;
    let pool = startup::open_database(&config)
        .await
        .map_err(|error| fail(error.to_string()))?;
    let clock = Arc::new(SystemClock);
    let ids = Arc::new(UuidV7Generator);
    match config.nats_url.clone() {
        Some(url) => {
            startup::spawn_event_relay(pool.clone(), url.clone(), clock.clone());
            startup::spawn_graded_consumers(pool.clone(), url, clock.clone(), ids.clone());
        }
        None => tracing::warn!("NATS_URL is not set: no event is sent or received"),
    }
    let state = Arc::new(AppState {
        pool,
        clock,
        ids,
        internal_key,
    });
    Ok(router(state))
}
