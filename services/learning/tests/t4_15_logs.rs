#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process. A note of a
//! report and the answers of the level check stay out of the log.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use serde_json::json;
use support::Api;
use support::grammar_files::{self as files, Content};
use support::grammar_sessions::{
    EIGHT_AND_FOUR, TOPIC, begin, exercises, hold, key, publish, right,
};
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
async fn f08_r02_logs_hold_no_note_and_no_answer() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let content = Content::standard(&["GR-1-01", TOPIC]);
    for code in [TOPIC, "GR-1-01"] {
        content.edit(&format!("topics/{code}.json"), |lesson| {
            lesson["exercises"] = files::exercises(code, &EIGHT_AND_FOUR);
        });
    }
    publish(&api, &content, &[TOPIC, "GR-1-01"], 1).await;
    hold(&api, TOPIC, &[9, 10, 11, 12]).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let e1 = exercises(&session)[0].0.clone();
    let reply = api
        .post_as(
            user,
            &format!("/api/v1/grammar/exercises/{e1}/report"),
            &json!({"reason": "typo", "note": "secretnote about the key"}),
            Some(&key()),
        )
        .await;
    assert_eq!(reply.status, 204);

    let placement = api.get_as(user, "/api/v1/grammar/placement").await;
    assert_eq!(placement.status, 200, "{}", placement.text());
    let first = placement.json()["questions"][0]["exercise_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let secret = right(&api, &first).await;
    assert!(!secret.is_null());
    let sent = api
        .post_as(
            user,
            "/api/v1/grammar/placement",
            &json!({"answers": [{"exercise_id": first, "value": "secretanswer"}]}),
            Some(&key()),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.text());

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(log.contains("grammar exercise reported"));
    assert!(log.contains("grammar placement saved"));
    assert!(!log.contains("secret"), "the log holds learner text");
}
