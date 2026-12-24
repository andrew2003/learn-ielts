use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use ai_media::adapters::object_store::{ObjectStore, S3Store};
use ai_media::adapters::{AdapterSet, RealFactory, provider_statuses};
use ai_media::app::{AppState, router};
use ai_media::config::{Config, resolve_internal_key, resolve_s3};
use ai_media::domain::profile::Profiles;
use ai_media::lanes;
use ai_media::sandbox::docker::{DockerSandbox, DockerSettings};
use ai_media::store::profiles as store_profiles;
use ai_media::worker::Worker;
use ai_media::{DEFAULT_PORT, SERVICE, startup};
use common::error::StartupError;
use common::events::{Clock, Outbox, SystemClock, UuidV7Generator};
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
    let adapters = Arc::new(
        AdapterSet::build(config.mode, &config.live_settings(), &RealFactory)
            .map_err(|error| fail(error.to_string()))?,
    );
    tracing::info!(mode = ?adapters.mode(), "model and speech adapters ready");
    let providers = provider_statuses(&adapters, config.anthropic_key.as_ref());
    let pool = startup::open_database(&config)
        .await
        .map_err(|error| fail(error.to_string()))?;
    let clock = Arc::new(SystemClock);
    let ids = Arc::new(UuidV7Generator);
    let report = store_profiles::seed_missing(&pool, &profiles, clock.now())
        .await
        .map_err(|_| fail("the AI profiles cannot be stored".to_owned()))?;
    for task in &report.seeded {
        tracing::info!(task = %task, "first AI profile stored");
    }
    for task in &report.differing {
        tracing::warn!(
            task = %task,
            "the profile file differs from the stored profile; the stored one stays active"
        );
    }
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
    let store: Option<Arc<dyn ObjectStore>> = match &config.s3 {
        None => None,
        Some(s3) => {
            let settings = resolve_s3(s3).map_err(|error| fail(error.to_string()))?;
            Some(Arc::new(S3Store::new(&settings)))
        }
    };
    let sandbox = Arc::new(DockerSandbox::new(DockerSettings {
        docker: config.file.docker.clone(),
        image: config.file.sandbox_image.clone(),
        tmp_base: config
            .file
            .tmp_dir
            .clone()
            .unwrap_or_else(std::env::temp_dir),
        parallel: config.file.workers,
    }));
    let material = lanes::material_source(&config, internal_key.clone(), clock.clone())
        .map_err(|error| fail(error.to_string()))?;
    let classify = lanes::classify_source(&config, internal_key.clone(), clock.clone())
        .map_err(|error| fail(error.to_string()))?;
    let mut lanes = lanes::build(
        &config,
        store.clone(),
        adapters.clone(),
        sandbox.clone(),
        material,
    );
    lanes::add_classify(&mut lanes, classify, adapters);
    let settings = Arc::new(lanes::general_worker_settings(&config));
    for _ in 0..config.workers {
        Worker::new(
            pool.clone(),
            clock.clone(),
            outbox.clone(),
            Arc::new(lanes.general.clone()),
            settings.clone(),
            wake.clone(),
        )
        .spawn();
    }
    if let Some(file_registry) = lanes.file {
        let reaper = sandbox.clone();
        let older_than = config.file.job_timeout + std::time::Duration::from_secs(60);
        tokio::spawn(async move {
            let removed = reaper.reap_leftovers(older_than).await;
            if removed > 0 {
                tracing::warn!(removed, "removed sandbox containers left by an earlier run");
            }
        });
        let file_registry = Arc::new(file_registry);
        let file_settings = Arc::new(lanes::file_worker_settings(&config));
        for _ in 0..config.file.workers {
            Worker::new(
                pool.clone(),
                clock.clone(),
                outbox.clone(),
                file_registry.clone(),
                file_settings.clone(),
                wake.clone(),
            )
            .spawn();
        }
    }
    let state = AppState {
        pool,
        clock,
        ids,
        internal_key,
        outbox,
        store,
        wake,
        providers,
    };
    Ok(router(Arc::new(state)))
}
