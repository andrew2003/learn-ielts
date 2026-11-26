use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use async_nats::jetstream::AckKind;
use async_nats::jetstream::Context;
use async_nats::jetstream::consumer::pull::Config as PullConfig;
use async_nats::jetstream::consumer::{AckPolicy, PullConsumer};
use futures_util::StreamExt;
use serde_json::{Map, Value};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::clock::{Clock, IdGenerator, SystemClock, UuidV7Generator};
use super::headers;

/// A message is handed to the handler at most this many times, then it goes to `dead_letters`.
/// The application counts deliveries itself (see [`CONSUMER_MAX_DELIVER`]).
pub const MAX_DELIVERIES: i64 = 5;
/// Waits before the 2nd, 3rd, 4th and 5th delivery.
pub const RETRY_DELAYS: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(2 * 60),
    Duration::from_secs(10 * 60),
];
pub const CONSUMER_ACK_WAIT: Duration = Duration::from_secs(30);
/// JetStream redelivers without limit. If it stopped after [`MAX_DELIVERIES`], an event whose
/// deliveries all failed before reaching the handler (database down, dead-letter write failed)
/// would disappear without a `dead_letters` row.
pub const CONSUMER_MAX_DELIVER: i64 = -1;
const MAX_ERROR_TEXT_CHARS: usize = 500;

const INSERT_PROCESSED: &str = "INSERT INTO processed_events (consumer, event_id, processed_at) \
    VALUES ($1, $2, $3) ON CONFLICT DO NOTHING";
const INSERT_DEAD_LETTER: &str = "INSERT INTO dead_letters \
    (id, consumer, event_id, subject, headers, payload, error, delivery_count, created_at) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)";

/// What the transport hands over: one message, no NATS types.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub subject: String,
    pub headers: Vec<(String, String)>,
    pub payload: Vec<u8>,
    /// 1 for the first delivery.
    pub delivery_count: i64,
}

impl Delivery {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// A delivery whose headers and body were read successfully.
#[derive(Debug, Clone, PartialEq)]
pub struct ReceivedEvent {
    pub event_id: Uuid,
    pub subject: String,
    pub occurred_at: OffsetDateTime,
    pub user_id: Option<Uuid>,
    pub trace_id: String,
    pub schema_version: i32,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EventParseError {
    #[error("missing or invalid {0} header")]
    Header(&'static str),
    #[error("event body is not valid JSON")]
    Body,
}

impl ReceivedEvent {
    pub fn parse(delivery: &Delivery) -> Result<Self, EventParseError> {
        let event_id = parse_header(delivery, headers::EVENT_ID, |text| {
            Uuid::parse_str(text).ok()
        })?;
        let occurred_at = parse_header(delivery, headers::OCCURRED_AT, |text| {
            OffsetDateTime::parse(text, &Rfc3339).ok()
        })?;
        let schema_version =
            parse_header(delivery, headers::SCHEMA_VERSION, |text| text.parse().ok())?;
        let trace_id = parse_header(delivery, headers::TRACE_ID, |text| Some(text.to_owned()))?;
        let user_id = match delivery.header(headers::USER_ID) {
            None => None,
            Some(text) => {
                Some(Uuid::parse_str(text).map_err(|_| EventParseError::Header(headers::USER_ID))?)
            }
        };
        let payload =
            serde_json::from_slice(&delivery.payload).map_err(|_| EventParseError::Body)?;
        Ok(Self {
            event_id,
            subject: delivery.subject.clone(),
            occurred_at,
            user_id,
            trace_id,
            schema_version,
            payload,
        })
    }
}

fn parse_header<T>(
    delivery: &Delivery,
    name: &'static str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<T, EventParseError> {
    delivery
        .header(name)
        .and_then(parse)
        .ok_or(EventParseError::Header(name))
}

/// What happened to one delivery, and so what the transport must do with the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The handler ran and committed: ack.
    Processed,
    /// Seen before: ack, the handler did not run.
    Duplicate,
    /// The handler failed and nothing was kept: ask for another delivery after `delay`.
    Retry { delay: Duration },
    /// Written to `dead_letters`: stop redelivery (term).
    DeadLettered,
}

/// Handler failure. The text goes to logs and `dead_letters`: never put an essay, answer,
/// transcript or other user content in it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct HandlerError(String);

impl HandlerError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl From<sqlx::Error> for HandlerError {
    fn from(error: sqlx::Error) -> Self {
        Self(error.to_string())
    }
}

/// Runs inside the transaction that also records the event as processed: both commit or
/// neither does.
pub trait EventHandler: Send + Sync {
    fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> impl Future<Output = Result<(), HandlerError>> + Send;
}

#[derive(Debug, thiserror::Error)]
pub enum ConsumerError {
    #[error("database error while handling an event: {0}")]
    Database(#[from] sqlx::Error),
    #[error("JetStream error: {0}")]
    Jetstream(String),
}

/// Clock and id source of the consumer, injected so tests are deterministic.
#[derive(Clone)]
pub struct EventContext {
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
}

impl Default for EventContext {
    fn default() -> Self {
        Self {
            clock: Arc::new(SystemClock),
            ids: Arc::new(UuidV7Generator),
        }
    }
}

/// Handles one delivery exactly once per (`consumer_name`, event id). The NATS ack is the
/// caller's job; see [`Outcome`].
pub async fn handle_delivery<H: EventHandler>(
    pool: &PgPool,
    consumer_name: &str,
    delivery: &Delivery,
    handler: &H,
    context: &EventContext,
) -> Result<Outcome, ConsumerError> {
    let event = match ReceivedEvent::parse(delivery) {
        Ok(event) => event,
        Err(error) => {
            dead_letter(
                pool,
                consumer_name,
                delivery,
                None,
                &error.to_string(),
                context,
            )
            .await?;
            tracing::error!(
                consumer = consumer_name,
                subject = %delivery.subject,
                error = %error,
                "unreadable event moved to dead letters"
            );
            return Ok(Outcome::DeadLettered);
        }
    };
    let mut transaction = pool.begin().await?;
    let recorded = sqlx::query(INSERT_PROCESSED)
        .bind(consumer_name)
        .bind(event.event_id)
        .bind(context.clock.now())
        .execute(&mut *transaction)
        .await?;
    if recorded.rows_affected() == 0 {
        transaction.rollback().await?;
        return Ok(Outcome::Duplicate);
    }
    match handler.handle(&mut transaction, &event).await {
        Ok(()) => {
            transaction.commit().await?;
            Ok(Outcome::Processed)
        }
        Err(error) => {
            transaction.rollback().await?;
            on_handler_failure(pool, consumer_name, delivery, &event, &error, context).await
        }
    }
}

async fn on_handler_failure(
    pool: &PgPool,
    consumer_name: &str,
    delivery: &Delivery,
    event: &ReceivedEvent,
    error: &HandlerError,
    context: &EventContext,
) -> Result<Outcome, ConsumerError> {
    let message: String = error
        .to_string()
        .chars()
        .take(MAX_ERROR_TEXT_CHARS)
        .collect();
    let count = delivery.delivery_count.max(1);
    if count < MAX_DELIVERIES {
        tracing::warn!(
            consumer = consumer_name,
            event_id = %event.event_id,
            trace_id = %event.trace_id,
            delivery_count = count,
            error = %message,
            "event handler failed, will be delivered again"
        );
        return Ok(Outcome::Retry {
            delay: retry_delay(count),
        });
    }
    dead_letter(
        pool,
        consumer_name,
        delivery,
        Some(event.event_id),
        &message,
        context,
    )
    .await?;
    tracing::error!(
        consumer = consumer_name,
        event_id = %event.event_id,
        trace_id = %event.trace_id,
        delivery_count = count,
        error = %message,
        "event moved to dead letters after the last delivery"
    );
    Ok(Outcome::DeadLettered)
}

/// Wait before the next delivery after delivery number `delivery_count` failed.
pub fn retry_delay(delivery_count: i64) -> Duration {
    let index = usize::try_from(delivery_count.saturating_sub(1)).unwrap_or(0);
    RETRY_DELAYS[index.min(RETRY_DELAYS.len() - 1)]
}

/// The same steps as a handler failure, so an outage does not turn into a hot loop.
fn delay_after_error(delivery_count: i64) -> Duration {
    retry_delay(delivery_count)
}

async fn dead_letter(
    pool: &PgPool,
    consumer_name: &str,
    delivery: &Delivery,
    event_id: Option<Uuid>,
    error: &str,
    context: &EventContext,
) -> Result<(), sqlx::Error> {
    let header_object: Map<String, Value> = delivery
        .headers
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect();
    let payload: Value = serde_json::from_slice(&delivery.payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&delivery.payload).into_owned()));
    sqlx::query(INSERT_DEAD_LETTER)
        .bind(context.ids.next_id())
        .bind(consumer_name)
        .bind(event_id)
        .bind(&delivery.subject)
        .bind(Value::Object(header_object))
        .bind(payload)
        .bind(error)
        .bind(i32::try_from(delivery.delivery_count).unwrap_or(i32::MAX))
        .bind(context.clock.now())
        .execute(pool)
        .await?;
    Ok(())
}

/// Where a durable consumer reads from.
#[derive(Debug, Clone)]
pub struct ConsumerSpec {
    pub stream: String,
    pub durable_name: String,
    pub filter_subject: String,
}

/// A durable pull consumer with explicit acks.
pub async fn ensure_consumer(
    jetstream: &Context,
    spec: &ConsumerSpec,
) -> Result<PullConsumer, ConsumerError> {
    let stream = jetstream
        .get_stream(&spec.stream)
        .await
        .map_err(|error| ConsumerError::Jetstream(error.to_string()))?;
    stream
        .create_consumer(PullConfig {
            durable_name: Some(spec.durable_name.clone()),
            ack_policy: AckPolicy::Explicit,
            ack_wait: CONSUMER_ACK_WAIT,
            max_deliver: CONSUMER_MAX_DELIVER,
            filter_subject: spec.filter_subject.clone(),
            ..PullConfig::default()
        })
        .await
        .map_err(|error| ConsumerError::Jetstream(error.to_string()))
}

/// Answers are confirmed by the server (double ack), so a lost answer is noticed here and the message
/// is simply delivered again and recognised as a duplicate.
/// Fetches up to `max_messages` (waiting at most `expires`), handles each and answers the
/// server: ack for `Processed` and `Duplicate`, nak with delay for `Retry`, term for `DeadLettered`.
pub async fn fetch_and_handle<H: EventHandler>(
    consumer: &PullConsumer,
    pool: &PgPool,
    consumer_name: &str,
    handler: &H,
    context: &EventContext,
    max_messages: usize,
    expires: Duration,
) -> Result<Vec<Outcome>, ConsumerError> {
    let mut messages = consumer
        .fetch()
        .max_messages(max_messages)
        .expires(expires)
        .messages()
        .await
        .map_err(|error| ConsumerError::Jetstream(error.to_string()))?;
    let mut outcomes = Vec::new();
    while let Some(next) = messages.next().await {
        let message = next.map_err(|error| ConsumerError::Jetstream(error.to_string()))?;
        let delivery = delivery_of(&message);
        let answer = match handle_delivery(pool, consumer_name, &delivery, handler, context).await {
            Ok(outcome) => outcome,
            Err(error) => {
                tracing::error!(consumer = consumer_name, error = %error, "event could not be handled");
                message
                    .double_ack_with(AckKind::Nak(Some(delay_after_error(
                        delivery.delivery_count,
                    ))))
                    .await
                    .map_err(|error| ConsumerError::Jetstream(error.to_string()))?;
                continue;
            }
        };
        let kind = match answer {
            Outcome::Processed | Outcome::Duplicate => AckKind::Ack,
            Outcome::Retry { delay } => AckKind::Nak(Some(delay)),
            Outcome::DeadLettered => AckKind::Term,
        };
        message
            .double_ack_with(kind)
            .await
            .map_err(|error| ConsumerError::Jetstream(error.to_string()))?;
        outcomes.push(answer);
    }
    Ok(outcomes)
}

fn delivery_of(message: &async_nats::jetstream::Message) -> Delivery {
    let headers = message
        .message
        .headers
        .as_ref()
        .map(|map| {
            map.iter()
                .flat_map(|(name, values)| {
                    values
                        .iter()
                        .map(move |value| (name.to_string(), value.as_str().to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    Delivery {
        subject: message.message.subject.to_string(),
        headers,
        payload: message.message.payload.to_vec(),
        delivery_count: message.info().map_or(1, |info| info.delivered),
    }
}

/// Handles messages until `shutdown` completes.
pub async fn run_consumer<H: EventHandler>(
    consumer: &PullConsumer,
    pool: &PgPool,
    consumer_name: &str,
    handler: &H,
    context: &EventContext,
    shutdown: impl Future<Output = ()>,
) {
    const BATCH: usize = 20;
    const WAIT: Duration = Duration::from_secs(5);
    tokio::pin!(shutdown);
    loop {
        let batch = fetch_and_handle(consumer, pool, consumer_name, handler, context, BATCH, WAIT);
        tokio::select! {
            () = &mut shutdown => return,
            result = batch => {
                if let Err(error) = result {
                    tracing::warn!(consumer = consumer_name, error = %error, "consumer batch failed");
                    tokio::select! {
                        () = &mut shutdown => return,
                        () = tokio::time::sleep(WAIT) => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_10_retry_delay_follows_the_delivery_count() {
        let seconds: Vec<u64> = [0, 1, 2, 3, 4, 5, 9]
            .into_iter()
            .map(|count| retry_delay(count).as_secs())
            .collect();
        assert_eq!(seconds, [5, 5, 30, 120, 600, 600, 600]);
    }

    #[test]
    fn t1_10_infrastructure_error_waits_by_delivery_count() {
        let seconds: Vec<u64> = [1, 2, 3, 4, 5, 6]
            .into_iter()
            .map(|count| delay_after_error(count).as_secs())
            .collect();
        assert_eq!(seconds, [5, 30, 120, 600, 600, 600]);
    }
}
