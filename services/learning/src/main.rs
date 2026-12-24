use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use common::error::StartupError;
use common::events::{Outbox, SystemClock, UuidV7Generator};
use std::time::Duration;

use learning::ai_media::http::HttpAiMedia;
use learning::ai_media::{self, AiMedia};
use learning::app::{AppState, router};
use learning::config::{Config, resolve_internal_key};
use learning::content::http::HttpContent;
use learning::content::{self, Content};
use learning::identity::http::HttpIdentity;
use learning::identity::{self, Identity};
use learning::lock::ExamLock;
use learning::practice::http::HttpPractice;
use learning::practice::{self, Practice};
use learning::speller::Speller;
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
    let practice: Arc<dyn Practice> = match config.practice_url.clone() {
        Some(url) => Arc::new(
            HttpPractice::new(&url, internal_key.clone(), clock.clone())
                .map_err(|_| fail("the practice client cannot be built".to_owned()))?,
        ),
        None => {
            tracing::warn!("PRACTICE_URL is not set: the exam lock closes nothing");
            Arc::new(practice::Unconfigured)
        }
    };
    let content: Arc<dyn Content> = match config.content_url.clone() {
        Some(url) => Arc::new(
            HttpContent::new(&url, internal_key.clone(), clock.clone())
                .map_err(|_| fail("the content client cannot be built".to_owned()))?,
        ),
        None => {
            tracing::warn!("CONTENT_URL is not set: no transcript can be read");
            Arc::new(content::Unconfigured)
        }
    };
    let ai_media: Arc<dyn AiMedia> = match config.ai_media_url.clone() {
        Some(url) => Arc::new(
            HttpAiMedia::new(&url, internal_key.clone(), clock.clone())
                .map_err(|_| fail("the ai-media client cannot be built".to_owned()))?,
        ),
        None => {
            tracing::warn!(
                "AI_MEDIA_URL is not set: sentences that are not stored cannot be translated"
            );
            Arc::new(ai_media::Unconfigured)
        }
    };
    let identity: Arc<dyn Identity> = match config.identity_url.clone() {
        Some(url) => Arc::new(
            HttpIdentity::new(&url, internal_key.clone(), clock.clone())
                .map_err(|_| fail("the identity client cannot be built".to_owned()))?,
        ),
        None => {
            tracing::warn!("IDENTITY_URL is not set: every learner has the default zone and plan");
            Arc::new(identity::Unconfigured)
        }
    };
    let translate_wait = Duration::from_secs(config.translate_wait_seconds);
    let lock = Arc::new(ExamLock::new(clock.clone(), practice.clone()));
    match config.nats_url.clone() {
        Some(url) => {
            startup::spawn_event_relay(pool.clone(), url.clone(), clock.clone());
            startup::spawn_error_word_consumer(
                pool.clone(),
                url.clone(),
                clock.clone(),
                ids.clone(),
            );
            startup::spawn_profile_consumer(pool.clone(), url.clone(), clock.clone(), ids.clone());
            startup::spawn_contribution_consumer(
                pool.clone(),
                url.clone(),
                clock.clone(),
                ids.clone(),
            );
            startup::spawn_graded_consumers(
                pool.clone(),
                url,
                clock.clone(),
                ids.clone(),
                lock.clone(),
            );
        }
        None => tracing::warn!("NATS_URL is not set: no event is sent or received"),
    }
    let state = Arc::new(AppState {
        pool,
        outbox: Outbox::with_sources(common::db::Service::Learning, clock.clone(), ids.clone()),
        clock,
        ids,
        internal_key,
        practice,
        content,
        lock,
        ai_media,
        identity,
        speller: Speller::default(),
        translate_wait,
        youglish_allowed: config.youglish_allowed,
    });
    let sweep = Duration::from_millis(config.apply_sweep_ms);
    learning::apply::spawn(state.clone(), sweep);
    learning::autofill::spawn(state.clone(), sweep);
    learning::error_words::spawn(state.clone(), sweep);
    learning::card_audio::spawn(state.clone(), sweep);
    learning::suggestions::spawn(state.clone(), sweep);
    learning::sentence_checks::spawn(state.clone(), sweep);
    learning::notify::spawn(state.clone(), learning::notify::TICK_EVERY);
    Ok(router(state))
}
