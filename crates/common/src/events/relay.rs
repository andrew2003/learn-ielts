use std::future::Future;
use std::time::Duration;

use async_nats::HeaderMap;
use async_nats::jetstream::Context;
use futures_util::FutureExt;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::clock::Clock;
use super::headers;

pub const RELAY_BATCH_SIZE: usize = 50;
pub const RELAY_INTERVAL: Duration = Duration::from_secs(1);
pub const PUBLISH_ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// Waits before the next try after the 1st, 2nd, 3rd failure; the last value repeats.
pub const RELAY_BACKOFF: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(2 * 60),
    Duration::from_secs(10 * 60),
];
const MAX_ERROR_TEXT_CHARS: usize = 500;
const STREAM_FULL_MARKERS: [&str; 3] = [
    "maximum bytes exceeded",
    "maximum messages exceeded",
    "10047",
];

const SELECT_DUE: &str = "SELECT event_id, subject, payload, user_id, trace_id, schema_version, \
    occurred_at, attempts FROM outbox_events \
    WHERE published_at IS NULL AND next_attempt_at <= $1 \
    ORDER BY next_attempt_at, event_id LIMIT $2 FOR UPDATE SKIP LOCKED";
const MARK_PUBLISHED: &str =
    "UPDATE outbox_events SET published_at = $2, last_error = NULL WHERE event_id = $1";
const MARK_FAILED: &str = "UPDATE outbox_events SET attempts = $2, next_attempt_at = $3, \
    last_error = $4 WHERE event_id = $1";

#[derive(sqlx::FromRow)]
struct DueEvent {
    event_id: Uuid,
    subject: String,
    payload: Value,
    user_id: Option<Uuid>,
    trace_id: String,
    schema_version: i32,
    occurred_at: OffsetDateTime,
    attempts: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishReport {
    pub published: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    #[error("database error in the relay: {0}")]
    Database(#[from] sqlx::Error),
    #[error("event {event_id} was not published ({published} sent before it): {message}")]
    Publish {
        event_id: Uuid,
        published: usize,
        message: String,
    },
}

/// Moves due rows from `outbox_events` to JetStream. Several relays may run at once.
#[derive(Debug, Clone)]
pub struct Relay {
    batch_size: usize,
    ack_timeout: Duration,
    send_message_id: bool,
}

impl Default for Relay {
    fn default() -> Self {
        Self {
            batch_size: RELAY_BATCH_SIZE,
            ack_timeout: PUBLISH_ACK_TIMEOUT,
            send_message_id: true,
        }
    }
}

impl Relay {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = batch_size.max(1);
        self
    }

    #[must_use]
    pub fn with_ack_timeout(mut self, ack_timeout: Duration) -> Self {
        self.ack_timeout = ack_timeout;
        self
    }

    /// Without `Nats-Msg-Id` JetStream cannot drop a repeat, so only the consumer's own
    /// dedupe stands between a repeat and the handler. Used to test that.
    #[must_use]
    pub fn without_message_id(mut self) -> Self {
        self.send_message_id = false;
        self
    }

    /// One batch. A published row gets `published_at` in the same transaction that holds its
    /// lock. The first failure is recorded (attempts, next try, error text) and ends the batch.
    pub async fn publish_due(
        &self,
        pool: &PgPool,
        jetstream: &Context,
        now: OffsetDateTime,
    ) -> Result<PublishReport, RelayError> {
        let mut transaction = pool.begin().await?;
        let batch_limit = i64::try_from(self.batch_size).unwrap_or(i64::MAX);
        let due: Vec<DueEvent> = sqlx::query_as(SELECT_DUE)
            .bind(now)
            .bind(batch_limit)
            .fetch_all(&mut *transaction)
            .await?;
        let mut published = 0;
        for event in due {
            match self.publish_one(jetstream, &event).await {
                Ok(()) => {
                    sqlx::query(MARK_PUBLISHED)
                        .bind(event.event_id)
                        .bind(now)
                        .execute(&mut *transaction)
                        .await?;
                    published += 1;
                }
                Err(message) => {
                    let attempts = event.attempts.saturating_add(1);
                    let next_attempt_at = now + backoff_after(attempts);
                    sqlx::query(MARK_FAILED)
                        .bind(event.event_id)
                        .bind(attempts)
                        .bind(next_attempt_at)
                        .bind(&message)
                        .execute(&mut *transaction)
                        .await?;
                    transaction.commit().await?;
                    log_failure(&event, attempts, &message);
                    return Err(RelayError::Publish {
                        event_id: event.event_id,
                        published,
                        message,
                    });
                }
            }
        }
        transaction.commit().await?;
        Ok(PublishReport { published })
    }

    async fn publish_one(&self, jetstream: &Context, event: &DueEvent) -> Result<(), String> {
        let body = serde_json::to_vec(&event.payload).map_err(|error| error.to_string())?;
        let headers = self.headers_of(event)?;
        let acknowledgement = jetstream
            .publish_with_headers(event.subject.clone(), headers, body.into())
            .await
            .map_err(|error| shorten(&error.to_string()))?;
        match tokio::time::timeout(self.ack_timeout, acknowledgement).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => Err(shorten(&error.to_string())),
            Err(_) => Err("timed out waiting for the JetStream acknowledgement".to_owned()),
        }
    }

    fn headers_of(&self, event: &DueEvent) -> Result<HeaderMap, String> {
        let occurred_at = event
            .occurred_at
            .format(&Rfc3339)
            .map_err(|error| error.to_string())?;
        let mut map = HeaderMap::new();
        if self.send_message_id {
            map.insert(headers::MESSAGE_ID, event.event_id.to_string());
        }
        map.insert(headers::EVENT_ID, event.event_id.to_string());
        map.insert(headers::OCCURRED_AT, occurred_at);
        if let Some(user_id) = event.user_id {
            map.insert(headers::USER_ID, user_id.to_string());
        }
        map.insert(headers::TRACE_ID, event.trace_id.clone());
        map.insert(headers::SCHEMA_VERSION, event.schema_version.to_string());
        Ok(map)
    }

    /// Calls [`Self::publish_due`] every [`RELAY_INTERVAL`] until `shutdown` completes. It starts
    /// the next batch at once while batches come back full.
    pub async fn run(
        &self,
        pool: &PgPool,
        jetstream: &Context,
        clock: &dyn Clock,
        shutdown: impl Future<Output = ()>,
    ) {
        tokio::pin!(shutdown);
        loop {
            let more_waiting = match self.publish_due(pool, jetstream, clock.now()).await {
                Ok(report) => report.published >= self.batch_size,
                Err(error) => {
                    tracing::warn!(error = %error, "relay batch ended early");
                    false
                }
            };
            if more_waiting {
                if (&mut shutdown).now_or_never().is_some() {
                    return;
                }
                continue;
            }
            tokio::select! {
                () = &mut shutdown => return,
                () = tokio::time::sleep(RELAY_INTERVAL) => {}
            }
        }
    }
}

fn backoff_after(attempts: i32) -> time::Duration {
    let index = usize::try_from(attempts.saturating_sub(1)).unwrap_or(0);
    let wait = RELAY_BACKOFF[index.min(RELAY_BACKOFF.len() - 1)];
    time::Duration::try_from(wait).unwrap_or(time::Duration::MAX)
}

fn shorten(text: &str) -> String {
    text.chars().take(MAX_ERROR_TEXT_CHARS).collect()
}

fn log_failure(event: &DueEvent, attempts: i32, message: &str) {
    let lowered = message.to_lowercase();
    if STREAM_FULL_MARKERS
        .iter()
        .any(|marker| lowered.contains(marker))
    {
        tracing::error!(
            alarm = "stream_full",
            event_id = %event.event_id,
            subject = %event.subject,
            trace_id = %event.trace_id,
            attempts,
            "the stream refused a new event; old events are kept"
        );
    } else {
        tracing::warn!(
            event_id = %event.event_id,
            subject = %event.subject,
            trace_id = %event.trace_id,
            attempts,
            error = %message,
            "event could not be published, it stays in the outbox"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_follows_the_list_and_repeats_the_last() {
        let seconds = |attempts| backoff_after(attempts).whole_seconds();
        assert_eq!(
            [seconds(1), seconds(2), seconds(3), seconds(4), seconds(9)],
            [5, 30, 120, 600, 600]
        );
        assert_eq!(seconds(0), 5);
    }
}
