//! Preparing the service before it serves: database account, connection, migrations, events.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect, provision, run_service_migrations,
};
use common::events::{
    Clock, ConsumerSpec, EventContext, IdGenerator, Relay, StreamSpec, ensure_consumer,
    ensure_stream, run_consumer,
};
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection, PgPool};

use crate::config::{Config, DATABASE_URL_VAR};
use crate::domain::text::percent_decode;
use crate::driver::{done_copy, events};

const NATS_RETRY: Duration = Duration::from_secs(5);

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
        if user != Service::Content.account() {
            return Err(BootstrapError::Config(format!(
                "{DATABASE_URL_VAR} must use the account `{}`",
                Service::Content.account()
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
                    service: Service::Content,
                    password,
                }],
            },
        )
        .await
        .map_err(|_| BootstrapError::Provision)?;
    }
    let pool = connect(&config.database_url, Service::Content)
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
                    match ensure_stream(&jetstream, &StreamSpec::for_service(Service::Content))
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

const TRASH_SWEEP_EVERY: Duration = Duration::from_secs(3600);

/// Once an hour deletes for good the tests that have been in the trash for 30 days. Logs only how
/// many went.
pub fn spawn_trash_sweeper(pool: PgPool, clock: Arc<dyn Clock>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match crate::store::trash::purge_trashed(&pool, clock.now()).await {
                Ok(0) => {}
                Ok(count) => tracing::info!(tests = count, "tests were purged from the trash"),
                Err(error) => tracing::warn!(error = %error, "the trash could not be swept"),
            }
            tokio::time::sleep(TRASH_SWEEP_EVERY).await;
        }
    })
}

/// Listens for the end of the jobs this service asked ai-media for. One durable consumer per
/// event name, so the many progress events are never read.
pub fn spawn_job_event_consumers(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> Vec<tokio::task::JoinHandle<()>> {
    let wanted = [
        (events::CONSUMER.to_owned(), events::COMPLETED),
        (format!("{}-failed", events::CONSUMER), events::FAILED),
    ];
    wanted
        .into_iter()
        .map(|(name, subject)| {
            let (pool, nats_url) = (pool.clone(), nats_url.clone());
            let context = EventContext {
                clock: clock.clone(),
                ids: ids.clone(),
            };
            tokio::spawn(async move {
                loop {
                    let spec = ConsumerSpec {
                        stream: StreamSpec::for_service(Service::AiMedia).name,
                        durable_name: name.clone(),
                        filter_subject: subject.to_owned(),
                    };
                    match async_nats::connect(&nats_url).await {
                        Ok(client) => {
                            let jetstream = async_nats::jetstream::new(client);
                            let stream = StreamSpec::for_service(Service::AiMedia);
                            let ready = match ensure_stream(&jetstream, &stream).await {
                                Ok(()) => ensure_consumer(&jetstream, &spec).await.ok(),
                                Err(_) => None,
                            };
                            if let Some(consumer) = ready {
                                tracing::info!(consumer = %name, "job event consumer started");
                                run_consumer(
                                    &consumer,
                                    &pool,
                                    &name,
                                    &events::JobEvents,
                                    &context,
                                    std::future::pending(),
                                )
                                .await;
                            } else {
                                tracing::warn!(consumer = %name, "cannot prepare the job event consumer");
                            }
                        }
                        Err(error) => {
                            tracing::warn!(error = %error, "NATS is not reachable; job events wait");
                        }
                    }
                    tokio::time::sleep(NATS_RETRY).await;
                }
            })
        })
        .collect()
}

/// Listens to the grading events of `practice` and keeps the copy "this learner has finished
/// this section". Connecting is retried every few seconds; the durable consumer remembers where
/// it was.
pub fn spawn_done_copy_consumer(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let context = EventContext { clock, ids };
        let stream = StreamSpec::for_service(Service::Practice);
        let spec = ConsumerSpec {
            stream: stream.name.clone(),
            durable_name: done_copy::CONSUMER.to_owned(),
            filter_subject: done_copy::GRADED.to_owned(),
        };
        loop {
            match async_nats::connect(&nats_url).await {
                Ok(client) => {
                    let jetstream = async_nats::jetstream::new(client);
                    let ready = match ensure_stream(&jetstream, &stream).await {
                        Ok(()) => ensure_consumer(&jetstream, &spec).await.ok(),
                        Err(_) => None,
                    };
                    if let Some(consumer) = ready {
                        tracing::info!("done copy consumer started");
                        run_consumer(
                            &consumer,
                            &pool,
                            done_copy::CONSUMER,
                            &done_copy::DoneCopy,
                            &context,
                            std::future::pending(),
                        )
                        .await;
                    } else {
                        tracing::warn!("cannot prepare the done copy consumer");
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "NATS is not reachable; not listening");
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
            credentials_of("postgres://content:p%40ss@127.0.0.1:5432/db"),
            Some(("content".to_owned(), "p@ss".to_owned()))
        );
        assert_eq!(credentials_of("postgres://content@127.0.0.1/db"), None);
        assert_eq!(credentials_of("nonsense"), None);
    }
}
