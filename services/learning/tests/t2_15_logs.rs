#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::content::{ContentError, SectionTranscript, TranscriptSentence};
use serde_json::json;
use support::Api;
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
async fn f03_r02_dictation_logs_no_input() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    let sentence = Uuid::now_v7();
    api.content.answer(Ok(SectionTranscript {
        section_id: section,
        audio: vec![],
        sentences: vec![TranscriptSentence {
            id: sentence,
            part: 1,
            index: 0,
            text: "SECRETSENTENCE".to_owned(),
            speaker: None,
            start_ms: 0,
            end_ms: 1000,
            question_numbers: vec![],
            words: vec![],
        }],
    }));
    buffer.0.lock().unwrap().clear();
    let body = json!({
        "op_id": Uuid::now_v7(), "section_id": section, "sentence_id": sentence,
        "level": "words", "input": "SECRETTYPED words",
        "score": {"total": 4, "correct": 4, "missing": 0, "extra": 0, "misspelled": 0,
            "wrong_form": 0, "ratio": 1},
        "hints_used": 0, "duration_ms": 10,
    });
    let key = Uuid::now_v7().to_string();
    let path = "/api/v1/listening/dictations";
    assert_eq!(api.post_as(user, path, &body, Some(&key)).await.status, 200);
    let mut bad = body.clone();
    bad["score"]["total"] = json!(0);
    assert_eq!(api.post_as(user, path, &bad, Some(&key)).await.status, 422);
    api.content.answer(Err(ContentError::Unavailable));
    assert_eq!(api.post_as(user, path, &body, Some(&key)).await.status, 503);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).into_owned();
    for secret in ["SECRETTYPED", "SECRETSENTENCE", &user.to_string(), &key] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
