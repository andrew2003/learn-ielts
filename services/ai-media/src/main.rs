use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use ai_media::adapters::{AdapterSet, RealFactory};
use ai_media::app::{AppState, router};
use ai_media::config::{Config, resolve_internal_key};
use ai_media::domain::profile::Profiles;
use ai_media::worker::{Registry, Worker};
use ai_media::{DEFAULT_PORT, SERVICE, startup};
use common::error::StartupError;
use common::events::{Outbox, SystemClock, UuidV7Generator};
use tokio::sync::Notify;

fn main() -> ExitCode {
    common::server::run_with(SERVICE, DEFAULT_PORT, start)
}

async fn start(bound: SocketAddr) -> Result<axum::Router, StartupError> {
    let fail = |message: String| StartupError::Start(message);
    let mut config = Config::from_env().map_err(|error| fail(error.to_string()))?;
    let internal_key =
        resolve_internal_key(&mut config, bound).map_err(|error| fail(error.to_string()))?;
    let profiles = match &config.profiles_file {
        None => Profiles::built_in(),
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|_| fail("the AI profiles file cannot be read".to_owned()))?;
            Profiles::from_json(&text).map_err(|error| fail(error.to_string()))?
        }
    };
    let adapters = AdapterSet::build(config.mode, &config.live_settings(), &RealFactory)
        .map_err(|error| fail(error.to_string()))?;
    tracing::info!(mode = ?adapters.mode(), "model and speech adapters ready");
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
    let outbox = Arc::new(Outbox::with_sources(
        common::db::Service::AiMedia,
        clock.clone(),
        ids.clone(),
    ));
    let wake = Arc::new(Notify::new());
    // The handlers of the job kinds are registered here by the tasks that bring them.
    let registry = Arc::new(Registry::new());
    let settings = Arc::new(config.worker_settings());
    for _ in 0..config.workers {
        Worker::new(
            pool.clone(),
            clock.clone(),
            outbox.clone(),
            registry.clone(),
            settings.clone(),
            wake.clone(),
        )
        .spawn();
    }
    let state = AppState {
        pool,
        clock,
        ids,
        internal_key,
        outbox,
        profiles: Arc::new(profiles),
        wake,
    };
    Ok(router(Arc::new(state)))
}
