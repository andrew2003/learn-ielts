//! Preparing the service before it serves: database account, connection, migrations.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect, provision, run_service_migrations,
};
use common::events::{Clock, EventContext, IdGenerator, Relay, StreamSpec, ensure_stream};
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection, PgPool};

use crate::config::{Config, DATABASE_URL_VAR};
use crate::events::contribution::{ContributionHandler, run_contribution_consumer};
use crate::events::error_recorded::{ErrorRecordedHandler, run_error_word_consumer};
use crate::events::graded::{GradedHandler, Source, run_graded_consumers};
use crate::events::model::{ModelHandler, run_model_consumer};
use crate::events::profile::{ProfileHandler, run_profile_consumer};
use crate::lock::ExamLock;

#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    #[error("{0}")]
    Config(String),
    #[error("cannot prepare the database account")]
    Provision,
    #[error("cannot connect to the database")]
    Connect,
    #[error("cannot update the database schema")]
    Migrate,
}

/// `%2F` becomes `/`, `+` becomes a space. A bad escape stays as written.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], escaped) {
            (b'%', Some(byte)) => {
                out.push(byte);
                index += 2;
            }
            (b'+', _) => out.push(b' '),
            (other, _) => out.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `user:password` part of a URL, decoded. Never logged.
fn credentials_of(url: &str) -> Option<(String, String)> {
    let authority = url.split_once("://")?.1.split('/').next()?;
    let userinfo = authority.rsplit_once('@')?.0;
    let (user, password) = userinfo.split_once(':')?;
    Some((percent_decode(user), percent_decode(password)))
}

/// With `DATABASE_ADMIN_URL` set, makes the account and schema of this service (and nothing
/// else) from the password in `DATABASE_URL`. Then connects as the service and migrates.
pub async fn open_database(config: &Config) -> Result<PgPool, BootstrapError> {
    if let Some(admin_url) = &config.database_admin_url {
        let (user, password) = credentials_of(&config.database_url).ok_or_else(|| {
            BootstrapError::Config(format!(
                "{DATABASE_URL_VAR} must carry a user and a password"
            ))
        })?;
        if user != Service::Learning.account() {
            return Err(BootstrapError::Config(format!(
                "{DATABASE_URL_VAR} must use the account `{}`",
                Service::Learning.account()
            )));
        }
        let options = PgConnectOptions::from_str(admin_url)
            .map_err(|_| BootstrapError::Config("DATABASE_ADMIN_URL is not valid".to_owned()))?;
        let database = options.get_database().unwrap_or_default().to_owned();
        let mut admin = PgConnection::connect_with(&options)
            .await
            .map_err(|_| BootstrapError::Connect)?;
        provision(
            &mut admin,
            &ProvisionRequest {
                database: &database,
                role_prefix: "",
                credentials: &[ServiceCredential {
                    service: Service::Learning,
                    password,
                }],
            },
        )
        .await
        .map_err(|_| BootstrapError::Provision)?;
    }
    let pool = connect(&config.database_url, Service::Learning)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "cannot connect to the database");
            BootstrapError::Connect
        })?;
    run_service_migrations(&pool, &crate::migrator())
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "migration failed");
            BootstrapError::Migrate
        })?;
    Ok(pool)
}

const NATS_RETRY: Duration = Duration::from_secs(5);

/// Sends outbox events to NATS when it is there. The service serves without it: events wait in
/// the outbox and go out when the broker comes back.
pub fn spawn_event_relay(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    match ensure_stream(&jetstream, &StreamSpec::for_service(Service::Learning))
                        .await
                    {
                        Ok(()) => {
                            tracing::info!("event relay started");
                            Relay::new()
                                .run(&pool, &jetstream, clock.as_ref(), std::future::pending())
                                .await;
                        }
                        Err(error) => tracing::warn!(error = %error, "cannot prepare the stream"),
                    }
                }
                Err(error) => tracing::warn!(error = %error, "NATS is not reachable; events wait"),
            }
            tokio::time::sleep(NATS_RETRY).await;
        }
    })
}

/// Listens to the grading events of `practice` until the process stops. Connecting is retried
/// every few seconds; the durable consumers remember where they were.
pub fn spawn_graded_consumers(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    lock: Arc<ExamLock>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let context = EventContext {
            clock: clock.clone(),
            ids,
        };
        let source = Source::practice();
        let handler = GradedHandler::new(&source.subject_root, clock).with_lock(lock);
        // The sender lives as long as this task: the consumers never get a stop signal.
        let (_keep_running, stop) = tokio::sync::watch::channel(false);
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    let run = run_graded_consumers(
                        &jetstream,
                        &source,
                        &pool,
                        &handler,
                        &context,
                        stop.clone(),
                    );
                    match run.await {
                        Ok(()) => return,
                        Err(error) => {
                            tracing::warn!(error = %error, "cannot listen to practice events");
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "NATS is not reachable; not listening")
                }
            }
            tokio::time::sleep(NATS_RETRY).await;
        }
    })
}

/// Listens to the service's own error events, so that a wrong word can become a card.
pub fn spawn_error_word_consumer(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let context = EventContext {
            clock: clock.clone(),
            ids,
        };
        let handler = ErrorRecordedHandler::new(clock);
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    let stream = StreamSpec::for_service(Service::Learning);
                    match ensure_stream(&jetstream, &stream).await {
                        Ok(()) => {
                            let run =
                                run_error_word_consumer(&jetstream, &pool, &handler, &context);
                            match run.await {
                                Ok(()) => return,
                                Err(error) => {
                                    tracing::warn!(error = %error, "cannot listen to error events");
                                }
                            }
                        }
                        Err(error) => tracing::warn!(error = %error, "cannot prepare the stream"),
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "NATS is not reachable; not listening")
                }
            }
            tokio::time::sleep(NATS_RETRY).await;
        }
    })
}

/// Listens to the profile events of `identity` until the process stops, so that a changed
/// zone or plan is read again. Connecting is retried every few seconds.
pub fn spawn_profile_consumer(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let context = EventContext { clock, ids };
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    match run_profile_consumer(&jetstream, &pool, &ProfileHandler, &context).await {
                        Ok(()) => return,
                        Err(error) => {
                            tracing::warn!(error = %error, "cannot listen to profile events");
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "NATS is not reachable; not listening")
                }
            }
            tokio::time::sleep(NATS_RETRY).await;
        }
    })
}

/// Listens to the model changes of `ai-media` until the process stops, to mark them on the
/// progress charts. Connecting is retried every few seconds.
pub fn spawn_model_consumer(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let context = EventContext { clock, ids };
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    match run_model_consumer(&jetstream, &pool, &ModelHandler, &context).await {
                        Ok(()) => return,
                        Err(error) => {
                            tracing::warn!(error = %error, "cannot listen to model events");
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "NATS is not reachable; not listening")
                }
            }
            tokio::time::sleep(NATS_RETRY).await;
        }
    })
}

/// Listens to the review events of `content` until the process stops, so that a contributor
/// is told. Connecting is retried every few seconds.
pub fn spawn_contribution_consumer(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let context = EventContext {
            clock: clock.clone(),
            ids: ids.clone(),
        };
        let handler = ContributionHandler::new(clock, ids);
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    let run = run_contribution_consumer(&jetstream, &pool, &handler, &context);
                    match run.await {
                        Ok(()) => return,
                        Err(error) => {
                            tracing::warn!(error = %error, "cannot listen to review events");
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "NATS is not reachable; not listening")
                }
            }
            tokio::time::sleep(NATS_RETRY).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_read_and_decoded() {
        assert_eq!(
            credentials_of("postgres://learning:p%40ss@127.0.0.1:5432/db"),
            Some(("learning".to_owned(), "p@ss".to_owned()))
        );
        assert_eq!(credentials_of("postgres://learning@127.0.0.1/db"), None);
        assert_eq!(credentials_of("nonsense"), None);
    }
}
