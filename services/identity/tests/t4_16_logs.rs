#![cfg(test)]

//! Own file: the log capture is process-wide, so no other test may share it.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use serde_json::json;
use support::{Harness, get, patch, put};
use tracing_subscriber::fmt::MakeWriter;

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
async fn f10_r03_logs_carry_no_answers() {
    let harness = Harness::new().await;
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let caller = harness.sign_in("answers@example.test").await.caller;
    let saved = harness.as_user(
        put("/api/v1/me/profile").fresh_key().json(&json!({
            "current_band": {"overall": 5.5, "writing": 4.5},
            "exam_date": "2031-07-19",
            "weakest_skill": "speaking",
        })),
        caller,
    );
    assert_eq!(harness.send(saved).await.status, 200);
    let bad = harness.as_user(
        put("/api/v1/me/profile")
            .fresh_key()
            .json(&json!({"current_band": {"overall": 6.3}, "exam_date": "2032-13-45"})),
        caller,
    );
    assert_eq!(harness.send(bad).await.status, 422);
    let settings = harness.as_user(
        patch("/api/v1/me/settings")
            .fresh_key()
            .json(&json!({"reminder_time": "05:47"})),
        caller,
    );
    assert_eq!(harness.send(settings).await.status, 200);
    let read = harness.as_user(get("/api/v1/me/profile"), caller);
    assert_eq!(harness.send(read).await.status, 200);

    let logs = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(!logs.is_empty(), "the capture works: something was logged");
    for secret in [
        "5.5",
        "4.5",
        "2031-07-19",
        "2032-13-45",
        "05:47",
        "speaking",
    ] {
        assert!(!logs.contains(secret), "{secret} is in the logs");
    }
}
