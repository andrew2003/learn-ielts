#[cfg(test)]
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::db::{Service, run_service_migrations};
use common::events::{
    Clock, Delivery, EnqueueError, EventContext, EventHandler, EventNameError, HandlerError,
    IdGenerator, MAX_EVENT_PAYLOAD_BYTES, NewEvent, Outbox, Outcome, ReceivedEvent,
    handle_delivery,
};
use serde_json::{Value, json};
use sqlx::migrate::Migrator;
use sqlx::{PgPool, Postgres, Transaction};
use support::{pool_for, provisioned_database, sqlstate};
use test_support::postgres::TestDatabase;
use test_support::temp_dir::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

const PERMISSION_DENIED: &str = "42501";

struct FixedClock(OffsetDateTime);

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        self.0
    }
}

struct FixedIds(Uuid);

impl IdGenerator for FixedIds {
    fn next_id(&self) -> Uuid {
        self.0
    }
}

#[cfg(test)]
fn instant() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

const TWO_TABLES: &str = "CREATE TABLE orders (id uuid PRIMARY KEY);\n\
                          CREATE TABLE effects (event_id uuid NOT NULL, note text NOT NULL);\n";

/// A service with its own two tables on top of the shared event tables.
#[cfg(test)]
async fn migrated(service: Service) -> (TestDatabase, PgPool, TempDir) {
    let database = provisioned_database().await;
    let dir = TempDir::new("events").unwrap();
    dir.write("20261126000001_two_tables.sql", TWO_TABLES)
        .unwrap();
    let pool = pool_for(&database, service).await;
    let migrator = Migrator::new(dir.path()).await.unwrap();
    run_service_migrations(&pool, &migrator).await.unwrap();
    (database, pool, dir)
}

#[cfg(test)]
fn new_event(name: &str) -> NewEvent {
    NewEvent {
        name: name.to_owned(),
        payload: json!({ "test_id": "t1" }),
        user_id: Some(Uuid::now_v7()),
        trace_id: "trace-1".to_owned(),
    }
}

#[cfg(test)]
async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn t1_10_shared_tables_exist_in_every_service_schema() {
    let database = provisioned_database().await;
    let dir = TempDir::new("empty-migrations").unwrap();
    for service in [Service::Content, Service::Practice] {
        let pool = pool_for(&database, service).await;
        let migrator = Migrator::new(dir.path()).await.unwrap();
        let applied = run_service_migrations(&pool, &migrator).await.unwrap();
        assert_eq!(applied, 0);
        run_service_migrations(&pool, &migrator).await.unwrap();
    }

    let mut admin = database.admin_connection().await.unwrap();
    for schema in ["content", "practice"] {
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT tablename::text FROM pg_tables WHERE schemaname = $1 ORDER BY tablename",
        )
        .bind(schema)
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert_eq!(
            tables,
            [
                "_common_migrations",
                "_sqlx_migrations",
                "audit_log",
                "dead_letters",
                "outbox_events",
                "processed_events"
            ],
            "{schema}"
        );
    }
    let practice = pool_for(&database, Service::Practice).await;
    let error = sqlx::query("SELECT * FROM content.outbox_events")
        .fetch_all(&practice)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(&error).as_deref(), Some(PERMISSION_DENIED));
}

#[tokio::test]
async fn t1_10_enqueue_commit_creates_one_row_rollback_none() {
    let (_database, pool, _dir) = migrated(Service::Identity).await;
    let outbox = Outbox::new(Service::Identity);

    let mut committed = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO orders (id) VALUES ($1)")
        .bind(Uuid::now_v7())
        .execute(&mut *committed)
        .await
        .unwrap();
    outbox
        .enqueue(&mut committed, new_event("identity.user.created.v1"))
        .await
        .unwrap();
    committed.commit().await.unwrap();

    let mut rolled_back = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO orders (id) VALUES ($1)")
        .bind(Uuid::now_v7())
        .execute(&mut *rolled_back)
        .await
        .unwrap();
    outbox
        .enqueue(&mut rolled_back, new_event("identity.user.deleted.v1"))
        .await
        .unwrap();
    rolled_back.rollback().await.unwrap();

    assert_eq!(count(&pool, "orders").await, 1);
    assert_eq!(count(&pool, "outbox_events").await, 1);
    let (subject, published, attempts): (String, Option<OffsetDateTime>, i32) =
        sqlx::query_as("SELECT subject, published_at, attempts FROM outbox_events")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (subject.as_str(), published, attempts),
        ("identity.user.created.v1", None, 0)
    );
}

#[tokio::test]
async fn t1_10_enqueue_uses_the_injected_clock_and_ids() {
    let (_database, pool, _dir) = migrated(Service::Identity).await;
    let id = Uuid::now_v7();
    let outbox = Outbox::with_sources(
        Service::Identity,
        Arc::new(FixedClock(instant())),
        Arc::new(FixedIds(id)),
    );
    let mut transaction = pool.begin().await.unwrap();

    let returned = outbox
        .enqueue(&mut transaction, new_event("identity.user.created.v1"))
        .await
        .unwrap();
    transaction.commit().await.unwrap();

    assert_eq!(returned, id);
    let (stored, occurred, version): (Uuid, OffsetDateTime, i32) =
        sqlx::query_as("SELECT event_id, occurred_at, schema_version FROM outbox_events")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((stored, occurred, version), (id, instant(), 1));
}

#[tokio::test]
async fn t1_10_enqueue_refuses_other_service_subject_bad_name_big_payload() {
    let (_database, pool, _dir) = migrated(Service::Identity).await;
    let outbox = Outbox::new(Service::Identity);
    let mut transaction = pool.begin().await.unwrap();

    let other_service = outbox
        .enqueue(&mut transaction, new_event("content.test.completed.v1"))
        .await;
    let bad_name = outbox
        .enqueue(&mut transaction, new_event("identity.User.Created.v1"))
        .await;
    let mut too_big = new_event("identity.user.created.v1");
    too_big.payload = Value::String("x".repeat(MAX_EVENT_PAYLOAD_BYTES - 1));
    let big = outbox.enqueue(&mut transaction, too_big).await;
    let mut exact = new_event("identity.user.created.v1");
    exact.payload = Value::String("x".repeat(MAX_EVENT_PAYLOAD_BYTES - 2));
    let at_the_limit = outbox.enqueue(&mut transaction, exact).await;
    transaction.commit().await.unwrap();

    assert!(matches!(
        other_service,
        Err(EnqueueError::Name(EventNameError::WrongService { .. }))
    ));
    assert!(matches!(
        bad_name,
        Err(EnqueueError::Name(EventNameError::BadShape))
    ));
    assert!(matches!(
        big,
        Err(EnqueueError::PayloadTooLarge { size, max })
            if size == MAX_EVENT_PAYLOAD_BYTES + 1 && max == MAX_EVENT_PAYLOAD_BYTES
    ));
    assert!(at_the_limit.is_ok());
    assert_eq!(count(&pool, "outbox_events").await, 1);
}

/// Writes one `effects` row per event, and fails while `fail` is set.
struct Recorder {
    calls: AtomicUsize,
    fail: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl Recorder {
    fn new(fail: bool) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            fail: std::sync::atomic::AtomicBool::new(fail),
        }
    }
}

impl EventHandler for Recorder {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        sqlx::query("INSERT INTO effects (event_id, note) VALUES ($1, 'seen')")
            .bind(event.event_id)
            .execute(&mut **transaction)
            .await?;
        if self.fail.load(Ordering::SeqCst) {
            return Err(HandlerError::new("handler failed on purpose"));
        }
        Ok(())
    }
}

#[cfg(test)]
fn delivery_of(event_id: Uuid, count: i64) -> Delivery {
    Delivery {
        subject: "identity.user.created.v1".to_owned(),
        headers: vec![
            ("Event-Id".to_owned(), event_id.to_string()),
            ("Occurred-At".to_owned(), "2027-01-15T08:00:00Z".to_owned()),
            ("Trace-Id".to_owned(), "trace-9".to_owned()),
            ("Schema-Version".to_owned(), "1".to_owned()),
        ],
        payload: br#"{"test_id":"t1"}"#.to_vec(),
        delivery_count: count,
    }
}

const CONSUMER: &str = "learning";

#[tokio::test]
async fn t1_10_handler_failure_rolls_back_everything() {
    let (_database, pool, _dir) = migrated(Service::Practice).await;
    let context = EventContext::default();
    let handler = Recorder::new(true);
    let event_id = Uuid::now_v7();

    let failed = handle_delivery(
        &pool,
        CONSUMER,
        &delivery_of(event_id, 1),
        &handler,
        &context,
    )
    .await
    .unwrap();

    assert_eq!(
        failed,
        Outcome::Retry {
            delay: Duration::from_secs(5)
        }
    );
    assert_eq!(count(&pool, "effects").await, 0);
    assert_eq!(count(&pool, "processed_events").await, 0);

    handler.fail.store(false, Ordering::SeqCst);
    let later = handle_delivery(
        &pool,
        CONSUMER,
        &delivery_of(event_id, 2),
        &handler,
        &context,
    )
    .await
    .unwrap();
    assert_eq!(later, Outcome::Processed);
    assert_eq!(count(&pool, "effects").await, 1);
    assert_eq!(count(&pool, "processed_events").await, 1);
}

#[tokio::test]
async fn t1_10_same_event_twice_runs_the_handler_once() {
    let (_database, pool, _dir) = migrated(Service::Practice).await;
    let context = EventContext::default();
    let handler = Recorder::new(false);
    let delivery = delivery_of(Uuid::now_v7(), 1);

    let first = handle_delivery(&pool, CONSUMER, &delivery, &handler, &context)
        .await
        .unwrap();
    let second = handle_delivery(&pool, CONSUMER, &delivery, &handler, &context)
        .await
        .unwrap();
    let other_consumer = handle_delivery(&pool, "content", &delivery, &handler, &context)
        .await
        .unwrap();

    assert_eq!(
        (first, second, other_consumer),
        (Outcome::Processed, Outcome::Duplicate, Outcome::Processed)
    );
    assert_eq!(handler.calls.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t1_10_two_workers_same_event() {
    let (_database, pool, _dir) = migrated(Service::Practice).await;
    let handler = Arc::new(Recorder::new(false));
    let context = EventContext::default();
    let delivery = delivery_of(Uuid::now_v7(), 1);

    let workers: Vec<_> = (0..8)
        .map(|_| {
            let (pool, handler, context, delivery) = (
                pool.clone(),
                handler.clone(),
                context.clone(),
                delivery.clone(),
            );
            tokio::spawn(async move {
                handle_delivery(&pool, CONSUMER, &delivery, handler.as_ref(), &context).await
            })
        })
        .collect();
    let mut outcomes = Vec::new();
    for worker in workers {
        outcomes.push(worker.await.unwrap().unwrap());
    }

    let processed = outcomes
        .iter()
        .filter(|o| **o == Outcome::Processed)
        .count();
    let duplicates = outcomes
        .iter()
        .filter(|o| **o == Outcome::Duplicate)
        .count();
    assert_eq!((processed, duplicates), (1, 7));
    assert_eq!(handler.calls.load(Ordering::SeqCst), 1);
    assert_eq!(count(&pool, "effects").await, 1);
}

#[tokio::test]
async fn t1_10_retry_delays_then_dead_letter() {
    let (_database, pool, _dir) = migrated(Service::Practice).await;
    let context = EventContext::default();
    let handler = Recorder::new(true);
    let event_id = Uuid::now_v7();

    let mut outcomes = Vec::new();
    for count in 1..=5 {
        outcomes.push(
            handle_delivery(
                &pool,
                CONSUMER,
                &delivery_of(event_id, count),
                &handler,
                &context,
            )
            .await
            .unwrap(),
        );
    }

    let retry = |seconds| Outcome::Retry {
        delay: Duration::from_secs(seconds),
    };
    assert_eq!(
        outcomes,
        [
            retry(5),
            retry(30),
            retry(120),
            retry(600),
            Outcome::DeadLettered
        ]
    );
    let (consumer, stored_id, count, error, payload): (String, Option<Uuid>, i32, String, Value) =
        sqlx::query_as(
            "SELECT consumer, event_id, delivery_count, error, payload FROM dead_letters",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (consumer.as_str(), stored_id, count, error.as_str()),
        (CONSUMER, Some(event_id), 5, "handler failed on purpose")
    );
    assert_eq!(payload, json!({ "test_id": "t1" }));
    assert_eq!(count_of(&pool, "dead_letters").await, 1);
    assert_eq!(count_of(&pool, "processed_events").await, 0);
}

#[cfg(test)]
async fn count_of(pool: &PgPool, table: &str) -> i64 {
    count(pool, table).await
}

#[tokio::test]
async fn t1_10_unreadable_events_go_to_dead_letters() {
    let (_database, pool, _dir) = migrated(Service::Practice).await;
    let context = EventContext::default();
    let handler = Recorder::new(false);
    let mut no_headers = delivery_of(Uuid::now_v7(), 1);
    no_headers.headers.clear();
    let mut bad_id = delivery_of(Uuid::now_v7(), 1);
    bad_id.headers[0].1 = "not-a-uuid".to_owned();
    let mut bad_body = delivery_of(Uuid::now_v7(), 1);
    bad_body.payload = b"plain text, not json".to_vec();

    for delivery in [&no_headers, &bad_id, &bad_body] {
        let outcome = handle_delivery(&pool, CONSUMER, delivery, &handler, &context)
            .await
            .unwrap();
        assert_eq!(outcome, Outcome::DeadLettered);
    }

    assert_eq!(count(&pool, "dead_letters").await, 3);
    assert_eq!(count(&pool, "processed_events").await, 0);
    assert_eq!(handler.calls.load(Ordering::SeqCst), 0);
    let raw: Value =
        sqlx::query_scalar("SELECT payload FROM dead_letters WHERE error LIKE '%JSON%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(raw, json!("plain text, not json"));
}
