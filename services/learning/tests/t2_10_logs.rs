#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::content::{
    AudioLink, ContentError, SectionTranscript, TranscriptSentence, TranscriptWord,
};
use learning::practice::PracticeError;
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
async fn f10_new_calls_log_no_text() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    let path = format!("/api/v1/listening/sections/{section}/transcript");
    api.content.answer(Ok(SectionTranscript {
        section_id: section,
        audio: vec![AudioLink {
            part: 1,
            url: "https://media.example.test/SECRETLINK".to_owned(),
            expires_at: "2026-12-14T09:30:00Z".to_owned(),
            duration_ms: 1_000,
        }],
        sentences: vec![TranscriptSentence {
            id: Uuid::now_v7(),
            part: 1,
            index: 0,
            text: "SECRETSENTENCE".to_owned(),
            speaker: None,
            start_ms: 0,
            end_ms: 1_000,
            question_numbers: vec![],
            words: vec![TranscriptWord {
                text: "SECRETWORD".to_owned(),
                start_ms: 0,
                end_ms: 500,
                low_confidence: false,
            }],
        }],
    }));
    api.practice.answer(Err(PracticeError::Unavailable));
    buffer.0.lock().unwrap().clear();

    let found = api.get_as(user, &path).await;
    assert_eq!(found.status, 200, "{}", found.text());
    assert!(found.text().contains("SECRETSENTENCE"));
    api.practice.open_exam(&[section]);
    api.lock.forget(user);
    assert_eq!(api.get_as(user, &path).await.status, 409);
    api.practice.answer(Ok(Default::default()));
    api.lock.forget(user);
    api.content.answer(Err(ContentError::Unavailable));
    assert_eq!(api.get_as(user, &path).await.status, 503);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).into_owned();
    for secret in [
        "SECRETSENTENCE",
        "SECRETWORD",
        "SECRETLINK",
        &user.to_string(),
    ] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
