#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::ai_media::fake::FillBehaviour;
use learning::ai_media::{AiMediaError, Filled};
use learning::autofill;
use learning::content::ContentError;
use learning::practice::{ActiveExam, PracticeError};
use serde_json::{Value, json};
use support::cards::{CARDS, api, delete, make, patch, path, post};
use support::xlsx::{base64, inline, workbook};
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
async fn f07_r01_card_logs_carry_no_text() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = api().await;
    let user = Uuid::now_v7();
    buffer.0.lock().unwrap().clear();
    // The lock warns when `practice` is silent: the log is known to be working.
    api.practice.answer(Err(PracticeError::Unavailable));
    assert_eq!(api.get_as(Uuid::now_v7(), CARDS).await.status, 200);
    api.practice.answer(Ok(ActiveExam::default()));
    api.clock.advance(600);

    let context = json!({"sentence": "SecretSentence here.", "source_kind": "manual"});
    let card = make(
        &api,
        user,
        json!({"headword": "SecretWord", "meaning_vi": "SecretMeaning", "context": context}),
    )
    .await;
    let note = json!({"ops": [{"field": "note", "base_revision": 0, "value": "SecretNote"}]});
    assert_eq!(patch(&api, user, &path(&card), &note).await.status, 200);
    // Refused bodies name the field, never the value.
    let bad = json!({"ops": [{"field": "cefr", "base_revision": 0, "value": "SecretLevel"}]});
    assert_eq!(patch(&api, user, &path(&card), &bad).await.status, 422);

    api.ai_media
        .behave_fill(FillBehaviour::Create(AiMediaError::Unavailable));
    autofill::run_once(&api.state).await;
    api.clock.advance(60);
    let filled: Value = json!({"paraphrases": ["SecretFill"], "note": "SecretFill"});
    api.ai_media.behave_fill(FillBehaviour::Done(Filled {
        known: true,
        fields: filled.as_object().unwrap().clone(),
    }));
    autofill::run_once(&api.state).await;
    api.clock.advance(60);
    assert_eq!(autofill::run_once(&api.state).await.filled, 1);

    let imports = format!("{CARDS}/imports");
    let list = json!({"kind": "paste", "text": "SecretImport - SecretGloss\nSecret\u{1}Broken"});
    let preview = post(&api, user, &imports, &list).await;
    assert_eq!(preview.status, 201, "{}", preview.text());
    let id = preview.json()["import_id"].as_str().unwrap().to_owned();
    let commit = post(&api, user, &format!("{imports}/{id}/commit"), &json!({})).await;
    assert_eq!(commit.status, 200, "{}", commit.text());
    let sheet = format!("<row r=\"1\">{}</row>", inline("A1", "SecretCell"));
    for bytes in [workbook(&sheet, &[]), b"SecretFile".to_vec()] {
        let body = json!({"kind": "xlsx", "data_base64": base64(&bytes)});
        post(&api, user, &imports, &body).await;
    }

    api.content.answer_clips(Err(ContentError::Unavailable));
    let clips = api.get_as(user, &format!("{}/clips", path(&card))).await;
    assert_eq!(clips.status, 503);
    let queue = api.get_as(user, "/api/v1/reviews/queue?games=true").await;
    assert_eq!(queue.status, 200, "{}", queue.text());
    post(
        &api,
        user,
        "/api/v1/games/patch_sentence/rounds",
        &json!({}),
    )
    .await;
    api.get_as(user, &format!("{CARDS}?q=SecretSearch")).await;
    delete(&api, user, &format!("{}?revision=2", path(&card))).await;

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(log.contains("practice did not answer"));
    assert!(!log.contains("secret"), "the log holds learner text");
}
