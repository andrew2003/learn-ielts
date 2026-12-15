use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use common::error::StartupError;
use common::events::{Outbox, SystemClock, UuidV7Generator};
use practice::app::{AppState, router};
use practice::clock::sweeper;
use practice::config::{Config, resolve_internal_key};
use practice::content::http::HttpContent;
use practice::content::{Content, Unconfigured};
use practice::regrade;
use practice::{DEFAULT_PORT, SERVICE, startup};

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
    let content: Arc<dyn Content> = match config.content_url.clone() {
        Some(url) => Arc::new(
            HttpContent::new(&url, internal_key.clone(), clock.clone())
                .map_err(|_| fail("the content client cannot be built".to_owned()))?,
        ),
        None => {
            tracing::warn!("CONTENT_URL is not set: no attempt can be created");
            Arc::new(Unconfigured)
        }
    };
    let ids = Arc::new(UuidV7Generator);
    match config.nats_url.clone() {
        Some(url) => {
            startup::spawn_event_relay(pool.clone(), url.clone(), clock.clone());
            startup::spawn_corrections_consumer(pool.clone(), url, clock.clone(), ids.clone());
        }
        None => tracing::warn!("NATS_URL is not set: events stay in the outbox"),
    }
    let state = Arc::new(AppState {
        pool,
        clock: clock.clone(),
        ids: ids.clone(),
        internal_key,
        content,
        outbox: Outbox::with_sources(common::db::Service::Practice, clock, ids),
    });
    sweeper::spawn(state.clone(), config.clock_sweep);
    regrade::spawn(state.clone(), regrade::INTERVAL);
    Ok(router(state))
}
