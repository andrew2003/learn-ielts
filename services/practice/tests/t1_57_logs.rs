#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use serde_json::json;
use support::{Api, Caller, op};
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
async fn f02_r10_result_is_not_logged() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let exam = api
        .started_custom(
            Caller::new(),
            |snapshot| snapshot["questions"][0]["prompt"] = json!("SECRETWORD in a prompt"),
            |answers| {
                answers["items"][0]["accepted"] = json!(["SECRETKEY"]);
                answers["items"][0]["evidence"] =
                    json!({"text": "SECRETEVIDENCE", "start_ms": 1, "end_ms": 2});
            },
        )
        .await;
    let highlight = json!([{
        "id": Uuid::now_v7(), "kind": "highlight", "question_id": exam.questions[0],
        "start": 0, "end": 10,
    }]);
    assert_eq!(
        api.put_annotations(exam.caller, &exam.id, &exam.token, 0, &highlight)
            .await
            .status,
        200
    );
    buffer.0.lock().unwrap().clear();
    let before = api.result(&exam).await;
    assert_eq!(before.status, 409);
    let given = op(&exam.questions[0], 1, json!("SECRETANSWER"), api.now());
    assert_eq!(api.submit(&exam, "user", &[given]).await.status, 200);
    let reply = api.result(&exam).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let text = reply.text();
    for secret in ["SECRETKEY", "SECRETEVIDENCE", "SECRETWORD", "SECRETANSWER"] {
        assert!(text.contains(secret), "the body holds {secret}");
    }
    let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    for secret in ["SECRETKEY", "SECRETEVIDENCE", "SECRETWORD", "SECRETANSWER"] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
