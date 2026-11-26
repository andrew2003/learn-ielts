#[cfg(test)]
mod support;

use std::collections::HashSet;
use std::io::Write;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_nats::ConnectOptions;
use async_nats::jetstream::{self, Context};
use common::db::{Service, run_service_migrations};
use common::events::{
    CONSUMER_MAX_DELIVER, ConsumerSpec, EventContext, EventHandler, HandlerError, NewEvent, Outbox,
    Outcome, ReceivedEvent, Relay, RelayError, StreamSpec, SystemClock, ensure_consumer,
    ensure_stream, fetch_and_handle,
};
use serde_json::{Value, json};
use sqlx::migrate::Migrator;
use sqlx::{PgPool, Postgres, Transaction};
use support::{pool_for, provisioned_database};
use test_support::nats::TestStream;
use test_support::postgres::TestDatabase;
use test_support::temp_dir::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

const FETCH_WAIT: Duration = Duration::from_secs(10);
const TABLES: &str = "CREATE TABLE orders (id uuid PRIMARY KEY, note text NOT NULL);\n";

struct Fixture {
    _database: TestDatabase,
    _dir: TempDir,
    stream: TestStream,
    pool: PgPool,
    jetstream: Context,
    outbox: Outbox,
}

#[cfg(test)]
async fn fixture(max_bytes: Option<i64>) -> Fixture {
    let stream = TestStream::new("identity").unwrap();
    let database = provisioned_database().await;
    let dir = TempDir::new("nats-events").unwrap();
    dir.write("20261126000001_orders.sql", TABLES).unwrap();
    let pool = pool_for(&database, Service::Identity).await;
    let migrator = Migrator::new(dir.path()).await.unwrap();
    run_service_migrations(&pool, &migrator).await.unwrap();
    let client = async_nats::connect(stream.url()).await.unwrap();
    let jetstream = jetstream::new(client);
    let mut spec = StreamSpec::new(stream.stream_name(), &[&stream.subjects()]);
    if let Some(max_bytes) = max_bytes {
        spec.max_bytes = max_bytes;
    }
    ensure_stream(&jetstream, &spec).await.unwrap();
    let outbox = Outbox::new(Service::Identity).with_subject_root(stream.subject_root());
    Fixture {
        _database: database,
        _dir: dir,
        stream,
        pool,
        jetstream,
        outbox,
    }
}

#[cfg(test)]
impl Fixture {
    async fn enqueue(&self, label: &str) -> Uuid {
        let mut transaction = self.pool.begin().await.unwrap();
        let id = self
            .outbox
            .enqueue(
                &mut transaction,
                NewEvent {
                    name: self.stream.event_name("user", "created"),
                    payload: json!({ "label": label }),
                    user_id: Some(Uuid::now_v7()),
                    trace_id: format!("trace-{label}"),
                },
            )
            .await
            .unwrap();
        transaction.commit().await.unwrap();
        id
    }

    async fn live_stream_messages(&self) -> u64 {
        let mut stream = self
            .jetstream
            .get_stream(self.stream.stream_name())
            .await
            .unwrap();
        stream.info().await.unwrap().state.messages
    }

    fn consumer_spec(&self, durable: &str) -> ConsumerSpec {
        ConsumerSpec {
            stream: self.stream.stream_name().to_owned(),
            durable_name: durable.to_owned(),
            filter_subject: self.stream.subjects(),
        }
    }
}

#[cfg(test)]
fn later(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::now_utc() + time::Duration::seconds(seconds)
}

struct CountingHandler {
    calls: AtomicUsize,
}

impl EventHandler for CountingHandler {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        sqlx::query("INSERT INTO orders (id, note) VALUES ($1, 'handled')")
            .bind(event.event_id)
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }
}

#[tokio::test]
async fn t1_10_data_written_while_nats_is_down() {
    let stream = TestStream::new("identity").unwrap();
    let database = provisioned_database().await;
    let dir = TempDir::new("nats-down").unwrap();
    dir.write("20261126000001_orders.sql", TABLES).unwrap();
    let pool = pool_for(&database, Service::Identity).await;
    let migrator = Migrator::new(dir.path()).await.unwrap();
    run_service_migrations(&pool, &migrator).await.unwrap();
    let outbox = Outbox::new(Service::Identity).with_subject_root(stream.subject_root());
    let secret = "essay-text-that-must-not-leak";
    let order_id = Uuid::now_v7();

    // No NATS client exists at all while the data and the event are written.
    let mut transaction = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO orders (id, note) VALUES ($1, 'kept')")
        .bind(order_id)
        .execute(&mut *transaction)
        .await
        .unwrap();
    let event_id = outbox
        .enqueue(
            &mut transaction,
            NewEvent {
                name: stream.event_name("user", "created"),
                payload: json!({ "code": secret }),
                user_id: None,
                trace_id: "trace-down".to_owned(),
            },
        )
        .await
        .unwrap();
    transaction.commit().await.unwrap();
    let orders: i64 = sqlx::query_scalar("SELECT count(*) FROM orders")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(orders, 1);

    // The relay points at a port nobody listens on.
    let closed_port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let dead_client = ConnectOptions::new()
        .retry_on_initial_connect()
        .connect(format!("nats://127.0.0.1:{closed_port}"))
        .await
        .unwrap();
    let dead_jetstream = jetstream::new(dead_client);
    let relay = Relay::new().with_ack_timeout(Duration::from_millis(300));
    let before = OffsetDateTime::now_utc();

    let failed = relay.publish_due(&pool, &dead_jetstream, before).await;

    assert!(
        matches!(failed, Err(RelayError::Publish { published: 0, .. })),
        "{failed:?}"
    );
    let (published_at, attempts, next_attempt_at, last_error): (
        Option<OffsetDateTime>,
        i32,
        OffsetDateTime,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT published_at, attempts, next_attempt_at, last_error FROM outbox_events WHERE event_id = $1",
    )
    .bind(event_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((published_at, attempts), (None, 1));
    assert!(next_attempt_at > before);
    let last_error = last_error.unwrap();
    assert!(!last_error.is_empty());
    assert!(!last_error.contains(secret), "{last_error}");

    // A relay that is not yet due does nothing; NATS back and the row is sent.
    let client = async_nats::connect(stream.url()).await.unwrap();
    let jetstream = jetstream::new(client);
    ensure_stream(
        &jetstream,
        &StreamSpec::new(stream.stream_name(), &[&stream.subjects()]),
    )
    .await
    .unwrap();
    let not_due = relay.publish_due(&pool, &jetstream, before).await.unwrap();
    assert_eq!(not_due.published, 0);
    let report = relay
        .publish_due(&pool, &jetstream, later(60))
        .await
        .unwrap();
    assert_eq!(report.published, 1);
    let published_at: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT published_at FROM outbox_events WHERE event_id = $1")
            .bind(event_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(published_at.is_some());

    let stream_handle = jetstream.get_stream(stream.stream_name()).await.unwrap();
    let message = stream_handle.get_raw_message(1).await.unwrap();
    let header = |name: &str| {
        message
            .headers
            .get(name)
            .map(|value| value.as_str().to_owned())
    };
    assert_eq!(header("Event-Id"), Some(event_id.to_string()));
    assert_eq!(header("Nats-Msg-Id"), Some(event_id.to_string()));
    assert_eq!(header("Trace-Id").as_deref(), Some("trace-down"));
    assert_eq!(header("Schema-Version").as_deref(), Some("1"));
    assert_eq!(header("User-Id"), None);
    assert!(header("Occurred-At").is_some_and(|text| text.ends_with('Z')));
    let body: Value = serde_json::from_slice(&message.payload).unwrap();
    assert_eq!(body, json!({ "code": secret }));
}

#[tokio::test]
async fn t1_10_event_sent_twice_is_handled_once() {
    let fixture = fixture(None).await;
    let event_id = fixture.enqueue("twice").await;
    // Without `Nats-Msg-Id` the stream cannot drop the second copy.
    let relay = Relay::new().without_message_id();
    relay
        .publish_due(&fixture.pool, &fixture.jetstream, later(0))
        .await
        .unwrap();
    // The relay crashed after sending and before saving: the row is sent again.
    sqlx::query("UPDATE outbox_events SET published_at = NULL WHERE event_id = $1")
        .bind(event_id)
        .execute(&fixture.pool)
        .await
        .unwrap();
    relay
        .publish_due(&fixture.pool, &fixture.jetstream, later(0))
        .await
        .unwrap();
    assert_eq!(fixture.live_stream_messages().await, 2);

    let consumer = ensure_consumer(&fixture.jetstream, &fixture.consumer_spec("learning"))
        .await
        .unwrap();
    let handler = CountingHandler {
        calls: AtomicUsize::new(0),
    };
    let outcomes = fetch_and_handle(
        &consumer,
        &fixture.pool,
        "learning",
        &handler,
        &EventContext::default(),
        2,
        FETCH_WAIT,
    )
    .await
    .unwrap();

    assert_eq!(outcomes, [Outcome::Processed, Outcome::Duplicate]);
    assert_eq!(handler.calls.load(Ordering::SeqCst), 1);
    let mut consumer = consumer;
    let info = consumer.info().await.unwrap();
    assert_eq!((info.num_ack_pending, info.num_pending), (0, 0));
}

#[tokio::test]
async fn t1_10_relay_run_stops_between_full_batches_on_shutdown() {
    let fixture = fixture(None).await;
    for label in ["first", "second", "third"] {
        fixture.enqueue(label).await;
    }
    let relay = Relay::new().with_batch_size(1);

    tokio::time::timeout(
        FETCH_WAIT,
        relay.run(
            &fixture.pool,
            &fixture.jetstream,
            &SystemClock,
            std::future::ready(()),
        ),
    )
    .await
    .unwrap();

    let unpublished: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE published_at IS NULL")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(unpublished, 2);
}

#[tokio::test]
async fn t1_10_consumer_leaves_the_delivery_limit_to_the_application() {
    let fixture = fixture(None).await;
    let mut consumer = ensure_consumer(&fixture.jetstream, &fixture.consumer_spec("learning"))
        .await
        .unwrap();

    let config = consumer.info().await.unwrap().config.clone();

    // JetStream must never stop redelivering on its own: an event that keeps failing because
    // the database is down would vanish without a dead letter.
    assert_eq!(config.max_deliver, CONSUMER_MAX_DELIVER);
    assert!(
        config.max_deliver <= 0,
        "max_deliver = {}",
        config.max_deliver
    );
}

#[tokio::test]
async fn t1_10_event_without_event_id_goes_to_dead_letters() {
    let fixture = fixture(None).await;
    let subject = fixture.stream.event_name("user", "created");
    fixture
        .jetstream
        .publish(subject, "{\"raw\":true}".into())
        .await
        .unwrap()
        .await
        .unwrap();
    let mut consumer = ensure_consumer(&fixture.jetstream, &fixture.consumer_spec("learning"))
        .await
        .unwrap();
    let handler = CountingHandler {
        calls: AtomicUsize::new(0),
    };

    let outcomes = fetch_and_handle(
        &consumer,
        &fixture.pool,
        "learning",
        &handler,
        &EventContext::default(),
        1,
        FETCH_WAIT,
    )
    .await
    .unwrap();

    assert_eq!(outcomes, [Outcome::DeadLettered]);
    assert_eq!(handler.calls.load(Ordering::SeqCst), 0);
    let (event_id, payload): (Option<Uuid>, Value) =
        sqlx::query_as("SELECT event_id, payload FROM dead_letters")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!((event_id, payload), (None, json!({ "raw": true })));
    let info = consumer.info().await.unwrap();
    assert_eq!((info.num_ack_pending, info.num_pending), (0, 0));
}

#[tokio::test]
async fn t1_10_stream_has_retention_and_limits() {
    let fixture = fixture(None).await;
    let spec = StreamSpec::new(fixture.stream.stream_name(), &[&fixture.stream.subjects()]);
    let mut handle = fixture
        .jetstream
        .get_stream(fixture.stream.stream_name())
        .await
        .unwrap();
    let first = handle.info().await.unwrap().clone();

    ensure_stream(&fixture.jetstream, &spec).await.unwrap();
    let second = handle.info().await.unwrap().clone();

    for config in [&first.config, &second.config] {
        assert_eq!(config.max_age, Duration::from_secs(14 * 24 * 60 * 60));
        assert_eq!(config.max_bytes, 1024 * 1024 * 1024);
        assert_eq!(config.discard, jetstream::stream::DiscardPolicy::New);
        assert_eq!(config.duplicate_window, Duration::from_secs(120));
        assert_eq!(config.storage, jetstream::stream::StorageType::File);
        assert_eq!(config.retention, jetstream::stream::RetentionPolicy::Limits);
    }
    assert_eq!(first.config, second.config);
    assert_eq!(first.created, second.created);

    let real = StreamSpec::for_service(Service::AiMedia);
    assert_eq!(real.name, "AI_MEDIA");
    assert_eq!(real.subjects, ["ai-media.>"]);
    assert_eq!(StreamSpec::for_service(Service::Identity).name, "IDENTITY");
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

#[cfg(test)]
impl Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Ok(mut inner) = self.0.lock() {
            inner.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn t1_10_full_stream_refuses_and_keeps_old() {
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let fixture = fixture(Some(4096)).await;
    for index in 0..40 {
        fixture.enqueue(&format!("fill-{index}")).await;
    }

    let result = Relay::new()
        .publish_due(&fixture.pool, &fixture.jetstream, later(0))
        .await;

    let Err(RelayError::Publish { published, .. }) = result else {
        panic!("a full stream must refuse the event: {result:?}");
    };
    assert!(published > 0 && published < 40, "{published}");
    assert_eq!(
        fixture.live_stream_messages().await,
        u64::try_from(published).unwrap()
    );
    let unpublished: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE published_at IS NULL")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(unpublished, i64::try_from(40 - published).unwrap());
    let refused: (i32, Option<String>) =
        sqlx::query_as("SELECT attempts, last_error FROM outbox_events WHERE attempts > 0")
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(refused.0, 1);
    let text = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("\"alarm\":\"stream_full\""), "{text}");
    assert!(!text.contains("label"), "payload leaked into logs: {text}");
    let first = fixture
        .jetstream
        .get_stream(fixture.stream.stream_name())
        .await
        .unwrap()
        .get_raw_message(1)
        .await
        .unwrap();
    assert!(!first.payload.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t1_10_two_relays_publish_each_row_once() {
    let fixture = fixture(None).await;
    for index in 0..10 {
        fixture.enqueue(&format!("row-{index}")).await;
    }
    let relay = Relay::new().with_batch_size(3).without_message_id();
    let now = later(0);

    let run = |relay: Relay, pool: PgPool, jetstream: Context| async move {
        let mut total = 0;
        loop {
            let report = relay.publish_due(&pool, &jetstream, now).await.unwrap();
            total += report.published;
            if report.published == 0 {
                return total;
            }
        }
    };
    let first = tokio::spawn(run(
        relay.clone(),
        fixture.pool.clone(),
        fixture.jetstream.clone(),
    ));
    let second = tokio::spawn(run(
        relay.clone(),
        fixture.pool.clone(),
        fixture.jetstream.clone(),
    ));
    let sent = first.await.unwrap() + second.await.unwrap();

    assert_eq!(sent, 10);
    let handle = fixture
        .jetstream
        .get_stream(fixture.stream.stream_name())
        .await
        .unwrap();
    let mut ids = HashSet::new();
    for sequence in 1..=10 {
        let message = handle.get_raw_message(sequence).await.unwrap();
        let id = message
            .headers
            .get("Event-Id")
            .map(|v| v.as_str().to_owned());
        ids.insert(id.unwrap());
    }
    assert_eq!(ids.len(), 10);
    assert_eq!(fixture.live_stream_messages().await, 10);
}
