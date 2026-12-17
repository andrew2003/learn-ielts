#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::practice::{ActiveExam, PracticeError};
use serde_json::json;
use support::cards::{CARDS, api, key, make, post};
use support::collocations::{COLLOCATIONS, add, answer, answer_body, items, send, start};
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
async fn f07_r20_logs_carry_no_phrase() {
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

    let card = make(
        &api,
        user,
        json!({"headword": "SecretWord", "meaning_vi": "SecretMeaning"}),
    )
    .await;
    let sync = json!({"items": [{
        "op_id": Uuid::now_v7(), "card_id": card["id"], "memory": "read", "game": "flashcard",
        "rating": "good", "elapsed_ms": 1, "reviewed_at": "2026-01-01T00:00:00Z",
    }, {"op_id": Uuid::now_v7(), "SecretField": "SecretValue"}]});
    for body in [sync, json!({"items": "SecretItems"})] {
        api.post_as(user, "/api/v1/sync/reviews", &body, Some(&key()))
            .await;
    }

    let deck = post(
        &api,
        user,
        "/api/v1/decks",
        &json!({"title": "SecretTitle"}),
    )
    .await;
    assert_eq!(deck.status, 201, "{}", deck.text());
    let deck = format!("/api/v1/decks/{}", deck.json()["id"].as_str().unwrap());
    let ids = json!({"add_card_ids": [card["id"]]});
    let filled = api.patch_as(user, &deck, &ids, Some(&key())).await;
    assert_eq!(filled.status, 200, "{}", filled.text());
    assert_eq!(api.get_as(user, &deck).await.status, 200);
    post(&api, user, &format!("{deck}/add"), &json!({})).await;

    let body = json!({
        "phrase": "secret progress",
        "pattern": "verb_noun",
        "meaning_vi": "SecretPhraseMeaning",
        "example": "A secret progress SecretExample.",
        "wrong_pairing": "secretly progress",
        "variants": ["secret headway"],
    });
    let made = add(&api, user, body).await;
    let refused = json!({"phrase": "secret thing", "pattern": "SecretPattern", "meaning_vi": "x"});
    assert_eq!(post(&api, user, COLLOCATIONS, &refused).await.status, 422);
    let session = start(&api, user).await;
    let mut item = items(&session)[0].clone();
    for value in ["", "secretly progress", "SecretTyped"] {
        item = answer(&api, user, &session, &item, value).await["next"].clone();
    }
    // Refused answers: the value is never written out.
    let stale = answer_body(&items(&session)[0], "SecretStale");
    assert_eq!(send(&api, user, &session, &stale).await.status, 409);
    for value in ["secret progress", "My secret progress SecretSentence."] {
        item = answer(&api, user, &session, &item, value).await["next"].clone();
    }
    api.get_as(user, &format!("{COLLOCATIONS}?q=secret")).await;
    api.get_as(user, "/api/v1/progress/collocations").await;
    api.clock.advance(60 * 24 * 60 * 60);
    api.get_as(user, "/api/v1/reviews/queue?games=true").await;
    let id = made["id"].as_str().unwrap();
    let path = format!("{COLLOCATIONS}/{id}");
    let ops = json!({"ops": [{"field": "note", "base_revision": 0, "value": "SecretNote"}]});
    api.patch_as(user, &path, &ops, Some(&key())).await;

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(log.contains("practice did not answer"));
    assert!(!log.contains("secret"), "the log holds learner text");
}
