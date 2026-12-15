//! Preparing the service before it serves: database account, connection, migrations.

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
use crate::events::corrections::{self, Corrections};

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
        if user != Service::Practice.account() {
            return Err(BootstrapError::Config(format!(
                "{DATABASE_URL_VAR} must use the account `{}`",
                Service::Practice.account()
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
                    service: Service::Practice,
                    password,
                }],
            },
        )
        .await
        .map_err(|_| BootstrapError::Provision)?;
    }
    let pool = connect(&config.database_url, Service::Practice)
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
                    match ensure_stream(&jetstream, &StreamSpec::for_service(Service::Practice))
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

/// Listens to the corrections of answer keys made by `content` and keeps one request for each,
/// for the regrade worker. Connecting is retried every few seconds; the durable consumer
/// remembers where it was.
pub fn spawn_corrections_consumer(
    pool: PgPool,
    nats_url: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let handler = Corrections::new(clock.clone());
        let context = EventContext { clock, ids };
        let stream = StreamSpec::for_service(Service::Content);
        let spec = ConsumerSpec {
            stream: stream.name.clone(),
            durable_name: corrections::CONSUMER.to_owned(),
            filter_subject: corrections::CORRECTED.to_owned(),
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
                        tracing::info!("corrections consumer started");
                        run_consumer(
                            &consumer,
                            &pool,
                            corrections::CONSUMER,
                            &handler,
                            &context,
                            std::future::pending(),
                        )
                        .await;
                    } else {
                        tracing::warn!("cannot prepare the corrections consumer");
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
            credentials_of("postgres://practice:p%40ss@127.0.0.1:5432/db"),
            Some(("practice".to_owned(), "p@ss".to_owned()))
        );
        assert_eq!(credentials_of("postgres://practice@127.0.0.1/db"), None);
        assert_eq!(credentials_of("nonsense"), None);
    }
}
