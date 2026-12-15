#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use common::events::{Delivery, EventContext, UuidV7Generator, handle_delivery};
use practice::events::corrections::{CONSUMER, CORRECTED, Corrections};
use practice::regrade;
use serde_json::json;
use support::{Api, Caller, answers_body, op, post, snapshot_of};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tracing_subscriber::fmt::MakeWriter;
use uuid::Uuid;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f01_r08_regrade_logs_no_answer_and_no_key() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    api.content.answer(Ok(snapshot.clone()));
    api.content.answer_answers(Ok(answers_body(&snapshot)));
    let created = api
        .call(
            caller,
            post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": "practice",
                "target": {"type": "section", "id": snapshot["section_id"]},
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let body = created.json();
    let given = op(
        snapshot["questions"][29]["id"].as_str().unwrap(),
        1,
        json!("SECRETANSWER"),
        api.now(),
    );
    let submitted = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/submit", body["id"].as_str().unwrap())).json(
                &json!({"lease_token": body["lease_token"], "reason": "user", "final_ops": [given]}),
            ),
        )
        .await;
    assert_eq!(submitted.status, 200, "{}", submitted.text());

    let mut keys = answers_body(&snapshot);
    keys["items"][29]["accepted"] = json!(["SECRETKEY", "SECRETANSWER"]);
    api.content.answer_answers(Ok(keys));
    let payload = json!({
        "correction_id": Uuid::now_v7(),
        "question_id": snapshot["questions"][29]["id"],
        "version": 1,
        "version_id": snapshot["version_id"],
        "scope": "user",
        "user_id": caller.user_id,
    });
    let message = Delivery {
        subject: CORRECTED.to_owned(),
        headers: vec![
            ("event-id".to_owned(), Uuid::now_v7().to_string()),
            (
                "occurred-at".to_owned(),
                OffsetDateTime::now_utc().format(&Rfc3339).unwrap(),
            ),
            ("schema-version".to_owned(), "1".to_owned()),
            ("trace-id".to_owned(), "trace-1".to_owned()),
            ("user-id".to_owned(), caller.user_id.to_string()),
        ],
        payload: payload.to_string().into_bytes(),
        delivery_count: 1,
    };
    let context = EventContext {
        clock: api.clock.clone(),
        ids: Arc::new(UuidV7Generator),
    };
    handle_delivery(
        &api.db.pool,
        CONSUMER,
        &message,
        &Corrections::new(api.clock.clone()),
        &context,
    )
    .await
    .unwrap();
    buffer.0.lock().unwrap().clear();
    let report = regrade::run_once(&api.state).await;
    assert_eq!(report.regraded, 1, "{report:?}");
    api.content
        .answer_answers(Err(practice::content::ContentError::Unavailable));
    regrade::run_once(&api.state).await;

    let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    for secret in ["SECRETANSWER", "SECRETKEY", "lease_token"] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
