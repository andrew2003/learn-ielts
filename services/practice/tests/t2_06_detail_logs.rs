#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use serde_json::json;
use support::{Api, Caller, get, op};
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
async fn f09_r14_detail_hides_other_users_and_needs_a_service_token() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let owner = Caller::new();
    let exam = api
        .started_custom(
            owner,
            |_| {},
            |answers| {
                answers["items"][0]["accepted"] = json!(["SECRETKEY"]);
                answers["items"][0]["evidence"] =
                    json!({"text": "SECRETEVIDENCE", "start_ms": 1, "end_ms": 2});
            },
        )
        .await;
    let given = op(&exam.questions[0], 1, json!("SECRETANSWER"), api.now());
    assert_eq!(api.submit(&exam, "user", &[given]).await.status, 200);
    buffer.0.lock().unwrap().clear();

    let path = |user: Uuid| format!("/internal/v1/attempts/{}/detail?user_id={user}", exam.id);
    let own = api.send(api.as_service(get(&path(owner.user_id)))).await;
    assert_eq!(own.status, 200, "{}", own.text());
    let text = own.text();
    for secret in ["SECRETKEY", "SECRETEVIDENCE", "SECRETANSWER"] {
        assert!(text.contains(secret), "the body holds {secret}");
    }

    let other = Caller::new();
    let foreign = api.send(api.as_service(get(&path(other.user_id)))).await;
    assert_eq!(foreign.status, 404, "{}", foreign.text());
    let missing = api
        .send(api.as_service(get(&format!(
            "/internal/v1/attempts/{}/detail?user_id={}",
            Uuid::now_v7(),
            owner.user_id
        ))))
        .await;
    assert_eq!(missing.status, 404);
    assert_eq!(foreign.without_trace(), missing.without_trace());
    assert!(!foreign.text().contains("SECRET"));

    let as_user = api.call(owner, get(&path(owner.user_id))).await;
    assert_eq!(as_user.status, 401, "{}", as_user.text());
    let unsigned = api.send(get(&path(owner.user_id))).await;
    assert_eq!(unsigned.status, 401);
    for (query, field) in [
        (String::new(), "user_id"),
        ("?user_id=nope".to_owned(), "user_id"),
        (
            format!("?user_id={}&user_id={}", owner.user_id, other.user_id),
            "user_id",
        ),
        (
            format!("?user_id={}&grade_version=0", owner.user_id),
            "grade_version",
        ),
        (
            format!("?user_id={}&grade_version=x", owner.user_id),
            "grade_version",
        ),
    ] {
        let reply = api
            .send(api.as_service(get(&format!(
                "/internal/v1/attempts/{}/detail{query}",
                exam.id
            ))))
            .await;
        assert_eq!(reply.status, 422, "{query}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field, "{query}");
    }
    let bad_id = api
        .send(api.as_service(get(&format!(
            "/internal/v1/attempts/nope/detail?user_id={}",
            owner.user_id
        ))))
        .await;
    assert_eq!(bad_id.status, 404);

    let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(!log.is_empty(), "the capture works");
    for secret in ["SECRETKEY", "SECRETEVIDENCE", "SECRETANSWER"] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
