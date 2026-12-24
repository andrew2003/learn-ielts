use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use common::error::StartupError;
use common::events::{Outbox, SystemClock, UuidV7Generator};
use identity::app::{AppState, router};
use identity::config::{Config, resolve_keys};
use identity::domain::random::SystemRandom;
use identity::mail::SmtpMailer;
use identity::{DEFAULT_PORT, SERVICE, cli, maintenance, startup};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => common::server::run_with(SERVICE, DEFAULT_PORT, start),
        Some("create-admin") => cli::run_create_admin(&args[1..]),
        Some("create-staff") => cli::run_create_staff(&args[1..]),
        Some("reset-2fa") => cli::run_reset_two_factor(&args[1..]),
        Some(_) => {
            eprintln!(
                "identity: unknown command; use no argument to serve, or `create-admin`, \
                 `create-staff`, `reset-2fa`"
            );
            ExitCode::FAILURE
        }
    }
}

async fn start(bound: SocketAddr) -> Result<axum::Router, StartupError> {
    let fail = |message: String| StartupError::Start(message);
    let mut config = Config::from_env().map_err(|error| fail(error.to_string()))?;
    let random = SystemRandom;
    let keys =
        resolve_keys(&mut config, bound, &random).map_err(|error| fail(error.to_string()))?;
    if keys.identity_key_is_temporary {
        tracing::warn!(
            "IDENTITY_SECRET_KEY is not set: a key for this run only is used; access tokens, \
             pending codes and two-step sign-in stop working at restart (run reset-2fa then)"
        );
    }
    let pool = startup::open_database(&config)
        .await
        .map_err(|error| fail(error.to_string()))?;
    let mailer = SmtpMailer::new(&config.smtp).map_err(|error| fail(error.to_string()))?;
    let clock = Arc::new(SystemClock);
    let ids = Arc::new(UuidV7Generator);
    maintenance::spawn(pool.clone(), clock.clone());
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
        random: Arc::new(random),
        mailer: Arc::new(mailer),
        keys: keys.identity,
        internal_key: keys.internal,
        outbox: Outbox::with_sources(common::db::Service::Identity, clock, ids),
    };
    Ok(router(Arc::new(state)))
}
