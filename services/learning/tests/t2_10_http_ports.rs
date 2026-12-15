//! The real clients of `practice` and `content`, against a small server of the test.

#![cfg(test)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use common::auth::{INTERNAL_AUTH_HEADER, InternalKey};
use common::events::{Clock, SystemClock};
use learning::content::http::HttpContent;
use learning::content::{Content, ContentError};
use learning::practice::http::HttpPractice;
use learning::practice::{Practice, PracticeError};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default)]
struct Seen {
    paths: Vec<String>,
    tokens: Vec<String>,
}

#[derive(Clone)]
struct Script {
    seen: Arc<Mutex<Seen>>,
    status: u16,
    body: Value,
    raw: Option<String>,
}

fn record(script: &Script, path: String, headers: &HeaderMap) {
    let mut seen = script.seen.lock().unwrap();
    seen.paths.push(path);
    seen.tokens.push(
        headers
            .get(INTERNAL_AUTH_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned(),
    );
}

fn answer(script: &Script) -> Response {
    let status = StatusCode::from_u16(script.status).unwrap();
    match &script.raw {
        Some(raw) => (status, raw.clone()).into_response(),
        None => (status, axum::Json(script.body.clone())).into_response(),
    }
}

async fn active_exam(
    State(script): State<Script>,
    Path(user): Path<String>,
    headers: HeaderMap,
) -> Response {
    record(
        &script,
        format!("/internal/v1/users/{user}/active-exam"),
        &headers,
    );
    answer(&script)
}

async fn transcript(
    State(script): State<Script>,
    Path(section): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let query = query.unwrap_or_default();
    record(
        &script,
        format!("/internal/v1/sections/{section}/transcript?{query}"),
        &headers,
    );
    answer(&script)
}

async fn serve(status: u16, body: Value, raw: Option<String>) -> (String, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let script = Script {
        seen: seen.clone(),
        status,
        body,
        raw,
    };
    let app = Router::new()
        .route("/internal/v1/users/{user}/active-exam", get(active_exam))
        .route(
            "/internal/v1/sections/{section}/transcript",
            get(transcript),
        )
        .with_state(script);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, seen)
}

fn practice(url: &str) -> HttpPractice {
    HttpPractice::new(url, InternalKey::development(), Arc::new(SystemClock)).unwrap()
}

fn content(url: &str) -> HttpContent {
    HttpContent::new(url, InternalKey::development(), Arc::new(SystemClock)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_the_practice_client_reads_the_active_exam_and_signs_its_call() {
    let (user, section, attempt) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let body = json!({
        "attempt_id": attempt,
        "section_ids": [section],
        "server_time": "2026-12-15T09:30:00Z",
        "lease_token": "ignored",
    });
    let (url, seen) = serve(200, body, None).await;
    let found = practice(&url).active_exam(user).await.unwrap();
    assert_eq!(found.attempt_id, Some(attempt));
    assert_eq!(found.section_ids, vec![section]);
    {
        let seen = seen.lock().unwrap();
        assert_eq!(
            seen.paths,
            [format!("/internal/v1/users/{user}/active-exam")]
        );
        let claims = InternalKey::development()
            .verify(&seen.tokens[0], SystemClock.now())
            .unwrap();
        assert!(claims.is_service_only());
        assert_eq!(claims.iss, "learning");
    }

    let none = json!({"attempt_id": null, "section_ids": [], "server_time": "x"});
    let (url, _) = serve(200, none, None).await;
    let empty = practice(&url).active_exam(user).await.unwrap();
    assert_eq!((empty.attempt_id, empty.section_ids.len()), (None, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_the_practice_client_says_unavailable_for_anything_else() {
    let user = Uuid::now_v7();
    for (status, body, raw) in [
        (500, json!({}), None),
        (401, json!({}), None),
        (200, json!({"nothing": true}), None),
        (200, json!({}), Some("not json".to_owned())),
        (200, json!({}), Some("x".repeat(3 * 1_048_576))),
    ] {
        let (url, _) = serve(status, body, raw).await;
        assert_eq!(
            practice(&url).active_exam(user).await.unwrap_err(),
            PracticeError::Unavailable
        );
    }
    assert_eq!(
        practice("http://127.0.0.1:1")
            .active_exam(user)
            .await
            .unwrap_err(),
        PracticeError::Unavailable
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_the_content_client_asks_with_the_user_and_the_audio_flag() {
    let (user, section) = (Uuid::now_v7(), Uuid::now_v7());
    let body = json!({
        "section_id": section,
        "version_id": Uuid::now_v7(),
        "audio": [],
        "sentences": [{
            "id": Uuid::now_v7(), "part": 1, "index": 0, "text": "Hello.", "speaker": null,
            "start_ms": 0, "end_ms": 900, "question_numbers": [1],
            "words": [{"text": "Hello", "start_ms": 0, "end_ms": 500, "low_confidence": true}],
            "storage_key": "uploads/x"
        }],
    });
    let (url, seen) = serve(200, body, None).await;
    let found = content(&url)
        .section_transcript(user, section, false)
        .await
        .unwrap();
    assert_eq!(found.section_id, section);
    assert_eq!(found.sentences[0].text, "Hello.");
    assert!(found.sentences[0].words[0].low_confidence);
    assert!(
        !serde_json::to_string(&found)
            .unwrap()
            .contains("storage_key")
    );
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.paths,
        [format!(
            "/internal/v1/sections/{section}/transcript?user_id={user}&audio=false"
        )]
    );
    assert!(
        InternalKey::development()
            .verify(&seen.tokens[0], SystemClock.now())
            .is_ok()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r05_the_content_client_maps_each_refusal() {
    let (user, section) = (Uuid::now_v7(), Uuid::now_v7());
    let problem = |code: &str| json!({"type": "about:blank", "status": 404, "code": code});
    for (status, body, expected) in [
        (404, problem("NO_TRANSCRIPT"), ContentError::NoTranscript),
        (404, problem("NOT_FOUND"), ContentError::NotFound),
        (410, problem("WITHDRAWN"), ContentError::NotFound),
        (500, json!({}), ContentError::Unavailable),
        (503, json!({}), ContentError::Unavailable),
        (200, json!({"section_id": "no"}), ContentError::Unavailable),
    ] {
        let (url, _) = serve(status, body, None).await;
        assert_eq!(
            content(&url)
                .section_transcript(user, section, true)
                .await
                .unwrap_err(),
            expected,
            "{status}"
        );
    }
    assert_eq!(
        content("http://127.0.0.1:1")
            .section_transcript(user, section, true)
            .await
            .unwrap_err(),
        ContentError::Unavailable
    );
}
