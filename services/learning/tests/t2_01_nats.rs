#![cfg(test)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_nats::HeaderMap;
use async_nats::jetstream::{self, Context};
use common::events::{
    Clock, EventContext, IdGenerator, StreamSpec, SystemClock, UuidV7Generator, ensure_stream,
};
use learning::events::graded::{
    GRADED_CONSUMER, GradedHandler, REGRADED_CONSUMER, Source, run_graded_consumers,
};
use serde_json::{Value, json};
use test_support::nats::TestStream;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::watch;
use uuid::Uuid;

use crate::support;

const WAIT: Duration = Duration::from_secs(30);

fn headers(event_id: Uuid, user_id: Uuid) -> HeaderMap {
    let mut map = HeaderMap::new();
    map.insert("Event-Id", event_id.to_string().as_str());
    map.insert("User-Id", user_id.to_string().as_str());
    map.insert(
        "Occurred-At",
        OffsetDateTime::now_utc().format(&Rfc3339).unwrap().as_str(),
    );
    map.insert("Schema-Version", "1");
    map.insert("Trace-Id", "trace-nats");
    map
}

async fn publish(
    jetstream: &Context,
    subject: String,
    event_id: Uuid,
    user_id: Uuid,
    body: &Value,
) {
    jetstream
        .publish_with_headers(subject, headers(event_id, user_id), body.to_string().into())
        .await
        .unwrap()
        .await
        .unwrap();
}

/// Waits until the consumer has nothing pending and nothing waiting for an ack.
async fn drained(jetstream: &Context, stream: &str, durable: &str) {
    let started = Instant::now();
    loop {
        let found = jetstream.get_stream(stream).await.unwrap();
        // The consumer is made by the running task; it may not exist yet.
        if let Ok(mut consumer) = found
            .get_consumer::<async_nats::jetstream::consumer::pull::Config>(durable)
            .await
        {
            let info = consumer.info().await.unwrap();
            if info.num_pending == 0
                && info.num_ack_pending == 0
                && info.delivered.stream_sequence > 0
            {
                return;
            }
        }
        assert!(started.elapsed() < WAIT, "consumer {durable} did not drain");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r01_nats_end_to_end_duplicate() {
    let db = support::Db::new().await;
    let stream = TestStream::new("practice").unwrap();
    let client = async_nats::connect(stream.url()).await.unwrap();
    let jetstream = jetstream::new(client);
    ensure_stream(
        &jetstream,
        &StreamSpec::new(stream.stream_name(), &[&stream.subjects()]),
    )
    .await
    .unwrap();
    let source = Source {
        stream: stream.stream_name().to_owned(),
        subject_root: stream.subject_root().to_owned(),
    };
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let ids: Arc<dyn IdGenerator> = Arc::new(UuidV7Generator);
    let handler = GradedHandler::new(&source.subject_root, clock.clone());
    let context = EventContext { clock, ids };
    let (stop, signal) = watch::channel(false);
    let pool = db.pool.clone();
    let runner_source = source.clone();
    let url = stream.url().to_owned();
    let runner = tokio::spawn(async move {
        let jetstream = jetstream::new(async_nats::connect(&url).await.unwrap());
        run_graded_consumers(
            &jetstream,
            &runner_source,
            &pool,
            &handler,
            &context,
            signal,
        )
        .await
        .unwrap();
    });

    let (user, attempt, event) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let graded = support::graded_payload(user, attempt, 1);
    let subject = stream.event_name("attempt", "graded");
    publish(&jetstream, subject.clone(), event, user, &graded).await;
    publish(&jetstream, subject, event, user, &graded).await;

    let mut regraded = support::graded_payload(user, attempt, 2);
    regraded["correction_id"] = json!(Uuid::now_v7());
    publish(
        &jetstream,
        stream.event_name("attempt", "regraded"),
        Uuid::now_v7(),
        user,
        &regraded,
    )
    .await;
    // Other events of the same stream are not for this service.
    publish(
        &jetstream,
        stream.event_name("attempt", "submitted"),
        Uuid::now_v7(),
        user,
        &json!({"attempt_id": attempt}),
    )
    .await;

    drained(&jetstream, stream.stream_name(), GRADED_CONSUMER).await;
    drained(&jetstream, stream.stream_name(), REGRADED_CONSUMER).await;

    let rows = db.count("SELECT count(*) FROM graded_events").await;
    let kinds: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM graded_events ORDER BY grade_version")
            .fetch_all(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        rows, 2,
        "one graded and one regraded, the repeat is not a third"
    );
    assert_eq!(kinds, ["graded", "regraded"]);
    assert_eq!(db.count("SELECT count(*) FROM processed_events").await, 2);

    stop.send(true).unwrap();
    tokio::time::timeout(WAIT, runner).await.unwrap().unwrap();
}
