//! The calls of the real `ai-media` client for card sounds, phrases and sentence checks, against
//! a small server of the test.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Json, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use common::auth::InternalKey;
use common::events::SystemClock;
use learning::ai_media::http::HttpAiMedia;
use learning::ai_media::{
    Accent, AiMedia, AiMediaError, CheckState, CollocationJob, PhraseState, SentenceCheckJob,
    SentenceText, Speech, SpeechJob,
};
use serde_json::{Value, json};
use uuid::Uuid;

/// `(path, Idempotency-Key, body)` of every request.
type Seen = Arc<Mutex<Vec<(String, Option<String>, Value)>>>;

#[derive(Clone)]
struct Script {
    seen: Seen,
    status: u16,
    body: Value,
}

async fn answer(
    State(script): State<Script>,
    uri: Uri,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let key = headers
        .get("Idempotency-Key")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = body.map(|Json(body)| body).unwrap_or(Value::Null);
    script
        .seen
        .lock()
        .unwrap()
        .push((uri.path().to_owned(), key, body));
    let status = StatusCode::from_u16(script.status).unwrap();
    (status, axum::Json(script.body.clone())).into_response()
}

async fn serve(status: u16, body: Value) -> (HttpAiMedia, Seen) {
    let script = Script {
        seen: Seen::default(),
        status,
        body,
    };
    let seen = script.seen.clone();
    let router = Router::new().fallback(answer).with_state(script);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client =
        HttpAiMedia::new(&base, InternalKey::development(), Arc::new(SystemClock)).unwrap();
    (client, seen)
}

fn speech() -> SpeechJob {
    SpeechJob {
        user_id: Uuid::now_v7(),
        text: "curator".to_owned(),
        unit: "word",
        accent: Accent::British,
        idempotency_key: Uuid::now_v7(),
    }
}

#[tokio::test]
async fn f07_r06_a_sound_is_asked_for_and_its_link_read() {
    let id = Uuid::now_v7();
    let job = speech();
    let (client, seen) = serve(202, json!({"job_id": id, "state": "queued"})).await;
    assert_eq!(client.speak(&job).await, Ok(Speech::Pending { job_id: id }));
    let (path, key, body) = seen.lock().unwrap()[0].clone();
    assert_eq!(path, "/internal/v1/tts");
    assert_eq!(key, Some(job.idempotency_key.to_string()));
    assert_eq!(
        body,
        json!({"unit": "word", "text": "curator", "accent": "british", "owner": "user",
            "user_id": job.user_id, "priority": "minutes"})
    );

    let made = json!({"audio_id": id, "fallback": true, "label": "AI_VOICE"});
    let (client, _) = serve(200, made).await;
    let ready = Speech::Ready {
        audio_id: id,
        fallback: true,
    };
    assert_eq!(client.speak(&job).await, Ok(ready));
    let (client, _) = serve(422, json!({"code": "NO_VOICE"})).await;
    assert_eq!(client.speak(&job).await, Ok(Speech::Unusable));
    let (client, _) = serve(503, json!({})).await;
    assert_eq!(client.speak(&job).await, Err(AiMediaError::Unavailable));

    let links = json!({"items": [{"audio_id": id, "url": "https://m/a",
        "expires_at": "2026-12-17T01:00:00Z"}]});
    let (client, seen) = serve(200, links).await;
    let found = client.audio_links(job.user_id, &[id]).await.unwrap();
    assert_eq!(found.get(&id).map(String::as_str), Some("https://m/a"));
    let (path, key, body) = seen.lock().unwrap()[0].clone();
    assert_eq!(path, "/internal/v1/tts/links");
    assert!(key.is_some());
    assert_eq!(body, json!({"user_id": job.user_id, "audio_ids": [id]}));
}

#[tokio::test]
async fn f07_r22_the_phrase_job_is_sent_and_read_in_the_shape_of_the_contract() {
    let (job_id, sentence) = (Uuid::now_v7(), Uuid::now_v7());
    let job = CollocationJob {
        user_id: Uuid::now_v7(),
        section_id: Uuid::now_v7(),
        dedupe_key: "collocations:u:s".to_owned(),
        idempotency_key: Uuid::now_v7(),
        sentences: vec![SentenceText {
            id: sentence,
            text: "We make progress.".to_owned(),
        }],
    };
    let (client, seen) = serve(202, json!({"job_id": job_id, "state": "queued"})).await;
    assert_eq!(client.create_collocations(&job).await, Ok(job_id));
    assert_eq!(
        seen.lock().unwrap()[0].2,
        json!({"kind": "vocab.collocations", "priority": "minutes",
            "dedupe_key": "collocations:u:s",
            "resource": {"type": "section", "id": job.section_id}, "user_id": job.user_id,
            "input": {"sentences": [{"id": sentence, "text": "We make progress."}]}})
    );

    let done = json!({"output": {"items": [{"phrase": "make progress", "pattern": "verb_noun",
        "sentence_id": sentence, "l1_match": "same", "meaning_vi": "x", "needs_check": true,
        "topic": "education"}], "dropped": []}});
    let (client, _) = serve(200, done).await;
    let state = client.collocations_result(job_id).await.unwrap();
    let PhraseState::Done(items) = state else {
        panic!("{state:?}");
    };
    assert_eq!(items.len(), 1);
    assert!(items[0].needs_check);
    assert_eq!(items[0].sentence_id, sentence);
    for (status, body, expected) in [
        (200, json!({"output": null}), PhraseState::Done(Vec::new())),
        (409, json!({"state": "running"}), PhraseState::Pending),
        (409, json!({"state": "failed"}), PhraseState::Failed),
        (404, json!({}), PhraseState::Failed),
    ] {
        let (client, _) = serve(status, body).await;
        assert_eq!(client.collocations_result(job_id).await, Ok(expected));
    }
}

#[tokio::test]
async fn f07_r23_the_check_job_is_sent_and_read_in_the_shape_of_the_contract() {
    let job_id = Uuid::now_v7();
    let job = SentenceCheckJob {
        user_id: Uuid::now_v7(),
        card_id: Uuid::now_v7(),
        dedupe_key: "sentence-check:u:o".to_owned(),
        idempotency_key: Uuid::now_v7(),
        phrase: "make progress".to_owned(),
        sentence: "I make progress.".to_owned(),
    };
    let (client, seen) = serve(202, json!({"job_id": job_id, "state": "queued"})).await;
    assert_eq!(client.create_sentence_check(&job).await, Ok(job_id));
    assert_eq!(
        seen.lock().unwrap()[0].2,
        json!({"kind": "vocab.sentence_check", "priority": "minutes",
            "dedupe_key": "sentence-check:u:o",
            "resource": {"type": "card", "id": job.card_id}, "user_id": job.user_id,
            "input": {"phrase": "make progress", "sentence": "I make progress."}})
    );

    let done = json!({"output": {"verdict": "correct", "comment_vi": "a", "comment_en": "b",
        "suggestion": null}});
    let (client, _) = serve(200, done).await;
    let state = client.sentence_check_result(job_id).await.unwrap();
    let CheckState::Done(Some(said)) = state else {
        panic!("{state:?}");
    };
    assert_eq!((said.verdict.as_str(), said.suggestion), ("correct", None));
    for (status, body, expected) in [
        (200, json!({"output": null}), CheckState::Done(None)),
        (409, json!({"state": "queued"}), CheckState::Pending),
        (409, json!({"state": "cancelled"}), CheckState::Failed),
        (404, json!({}), CheckState::Failed),
    ] {
        let (client, _) = serve(status, body).await;
        assert_eq!(client.sentence_check_result(job_id).await, Ok(expected));
    }
}
