//! The two new calls of the real clients, against a small server of the test.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Json, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use common::auth::InternalKey;
use common::events::SystemClock;
use learning::ai_media::http::HttpAiMedia;
use learning::ai_media::{AiMedia, AiMediaError, FillJob, FillState};
use learning::content::http::HttpContent;
use learning::content::{Content, ContentError};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default)]
struct Seen {
    requests: Vec<(String, Option<String>, Value)>,
}

#[derive(Clone)]
struct Script {
    seen: Arc<Mutex<Seen>>,
    status: u16,
    body: Value,
}

fn answer(script: &Script) -> Response {
    let status = StatusCode::from_u16(script.status).unwrap();
    (
        status,
        [("Retry-After", "7")],
        axum::Json(script.body.clone()),
    )
        .into_response()
}

fn record(script: &Script, path: String, headers: &HeaderMap, body: Value) {
    let key = headers
        .get("Idempotency-Key")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    script.seen.lock().unwrap().requests.push((path, key, body));
}

async fn search(
    State(script): State<Script>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    record(&script, query.unwrap_or_default(), &headers, Value::Null);
    answer(&script)
}

async fn create(
    State(script): State<Script>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    record(&script, "jobs".to_owned(), &headers, body);
    answer(&script)
}

async fn result(
    State(script): State<Script>,
    Path(job): Path<String>,
    headers: HeaderMap,
) -> Response {
    record(&script, job, &headers, Value::Null);
    answer(&script)
}

async fn serve(status: u16, body: Value) -> (String, Arc<Mutex<Seen>>) {
    let script = Script {
        seen: Arc::default(),
        status,
        body,
    };
    let seen = script.seen.clone();
    let router = Router::new()
        .route("/internal/v1/transcripts/search", get(search))
        .route("/internal/v1/jobs", post(create))
        .route("/internal/v1/jobs/{job_id}/result", get(result))
        .with_state(script);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}"), seen)
}

fn content(base: &str) -> HttpContent {
    HttpContent::new(base, InternalKey::development(), Arc::new(SystemClock)).unwrap()
}

fn ai_media(base: &str) -> HttpAiMedia {
    HttpAiMedia::new(base, InternalKey::development(), Arc::new(SystemClock)).unwrap()
}

#[tokio::test]
async fn f07_r05_the_clip_search_encodes_the_word_and_reads_the_pieces() {
    let section = Uuid::now_v7();
    let body = json!({"items": [{
        "test_id": Uuid::now_v7(), "test_title": "T", "section_id": section,
        "version_id": Uuid::now_v7(), "sentence_id": Uuid::now_v7(), "part": 1,
        "text": "a & b", "accent": null,
        "audio": {"url": "https://m/a", "expires_at": "2026-12-16T01:10:00Z"},
        "start_ms": 1, "end_ms": 2,
    }]});
    let (base, seen) = serve(200, body).await;
    let user = Uuid::now_v7();
    let clips = content(&base)
        .word_clips(user, "a&limit=50 b", 20)
        .await
        .unwrap();
    assert_eq!(clips.len(), 1);
    assert_eq!(
        (clips[0].section_id, clips[0].accent.as_deref()),
        (section, None)
    );
    assert_eq!(
        seen.lock().unwrap().requests[0].0,
        format!("user_id={user}&word=a%26limit%3D50%20b&limit=20")
    );

    let (base, _) = serve(422, json!({})).await;
    let refused = content(&base).word_clips(user, "x", 20).await;
    assert_eq!(refused, Err(ContentError::Unavailable));
}

fn job() -> FillJob {
    FillJob {
        user_id: Uuid::now_v7(),
        card_id: Uuid::now_v7(),
        dedupe_key: "vocab.autofill:u:c:r".to_owned(),
        idempotency_key: Uuid::now_v7(),
        word: "curator".to_owned(),
        pos: Some("noun".to_owned()),
        context: None,
        meaning_en: None,
        meaning_vi: Some("x".to_owned()),
        want: vec!["cefr", "topic"],
    }
}

#[tokio::test]
async fn f07_r01_the_fill_job_is_sent_in_the_shape_of_the_contract() {
    let id = Uuid::now_v7();
    let (base, seen) = serve(202, json!({"job_id": id, "state": "queued"})).await;
    let job = job();
    assert_eq!(ai_media(&base).create_fill(&job).await, Ok(id));
    let (_, key, body) = seen.lock().unwrap().requests[0].clone();
    assert_eq!(key, Some(job.idempotency_key.to_string()));
    assert_eq!(
        body,
        json!({
            "kind": "vocab.autofill",
            "priority": "minutes",
            "dedupe_key": "vocab.autofill:u:c:r",
            "resource": {"type": "card", "id": job.card_id},
            "user_id": job.user_id,
            "input": {"word": "curator", "pos": "noun", "meaning_vi": "x", "want": ["cefr", "topic"]},
        })
    );

    let (base, _) = serve(429, json!({})).await;
    assert_eq!(
        ai_media(&base).create_fill(&job).await,
        Err(AiMediaError::QuotaExceeded {
            retry_after: std::time::Duration::from_secs(7)
        })
    );
    let (base, _) = serve(500, json!({})).await;
    assert_eq!(
        ai_media(&base).create_fill(&job).await,
        Err(AiMediaError::Unavailable)
    );
}

#[tokio::test]
async fn f07_r01_the_fill_result_is_read() {
    let done = json!({"output": {"known": true, "fields": {"cefr": "B1"}}});
    let (base, _) = serve(200, done).await;
    let state = ai_media(&base).fill_result(Uuid::now_v7()).await.unwrap();
    let FillState::Done(Some(filled)) = state else {
        panic!("{state:?}");
    };
    assert!(filled.known);
    assert_eq!(filled.fields["cefr"], "B1");

    for (status, body, expected) in [
        (200, json!({"output": null}), FillState::Done(None)),
        (409, json!({"state": "running"}), FillState::Pending),
        (409, json!({"state": "failed"}), FillState::Failed),
        (404, json!({}), FillState::Failed),
    ] {
        let (base, _) = serve(status, body).await;
        assert_eq!(
            ai_media(&base).fill_result(Uuid::now_v7()).await,
            Ok(expected)
        );
    }
}
