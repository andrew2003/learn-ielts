#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::ai_media::AiMediaError;
use learning::ai_media::fake::Behaviour;
use learning::content::{SectionTranscript, TranscriptSentence};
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
async fn f03_r20_translation_never_logs_text() {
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
    let path = format!("/api/v1/listening/sections/{section}/translations");
    let body = json!({"sentence_ids": [sentence], "lang": "both"});
    let key = Uuid::now_v7().to_string();
    buffer.0.lock().unwrap().clear();

    assert_eq!(
        api.post_as(user, &path, &body, Some(&key)).await.status,
        200
    );
    api.ai_media.behave(Behaviour::Failed);
    let other = json!({"sentence_ids": [sentence], "lang": "vi"});
    assert_eq!(
        api.post_as(user, &path, &other, Some(&key)).await.status,
        200
    );
    api.content.answer(Ok(SectionTranscript {
        section_id: section,
        audio: vec![],
        sentences: vec![TranscriptSentence {
            id: sentence,
            part: 1,
            index: 0,
            text: "SECRETEDITED".to_owned(),
            speaker: None,
            start_ms: 0,
            end_ms: 1000,
            question_numbers: vec![],
            words: vec![],
        }],
    }));
    assert_eq!(
        api.post_as(user, &path, &other, Some(&key)).await.status,
        503
    );
    api.ai_media
        .behave(Behaviour::Create(AiMediaError::Unavailable));
    assert_eq!(
        api.post_as(user, &path, &body, Some(&key)).await.status,
        503
    );

    let logged = String::from_utf8_lossy(&buffer.0.lock().unwrap()).into_owned();
    for secret in ["SECRETSENTENCE", "SECRETEDITED", "VI:", "EN:"] {
        assert!(!logged.contains(secret), "{secret}: {logged}");
    }
    assert!(
        logged.contains("the translation job did not succeed"),
        "the failure is logged without text: {logged}"
    );
}
