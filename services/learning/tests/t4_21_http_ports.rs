//! The three calls of the guided listening session, against a small server of the test.

#![cfg(test)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use common::auth::InternalKey;
use common::events::SystemClock;
use learning::content::http::HttpContent;
use learning::content::{Content, ContentError, LessonSource};
use learning::practice::http::HttpPractice;
use learning::practice::{DetailError, Practice};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone)]
struct Script {
    paths: Arc<Mutex<Vec<String>>>,
    status: u16,
    body: Value,
}

async fn answer(State(script): State<Script>, uri: Uri) -> Response {
    script.paths.lock().unwrap().push(uri.to_string());
    let status = StatusCode::from_u16(script.status).unwrap();
    (status, axum::Json(script.body)).into_response()
}

async fn serve(status: u16, body: Value) -> (String, Arc<Mutex<Vec<String>>>) {
    let paths = Arc::new(Mutex::new(Vec::new()));
    let script = Script {
        paths: paths.clone(),
        status,
        body,
    };
    let app = Router::new().fallback(get(answer)).with_state(script);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, paths)
}

fn content(url: &str) -> HttpContent {
    HttpContent::new(url, InternalKey::development(), Arc::new(SystemClock)).unwrap()
}

fn practice(url: &str) -> HttpPractice {
    HttpPractice::new(url, InternalKey::development(), Arc::new(SystemClock)).unwrap()
}

#[tokio::test]
async fn f03_r04_the_parts_call_reads_the_list() {
    let (user, id) = (Uuid::now_v7(), Uuid::now_v7());
    let (url, paths) = serve(
        200,
        json!({"items": [{
            "test_id": id, "section_id": id, "version_id": id, "source": "ai_made",
            "level": 2, "has_transcript": true, "done": false,
            "created_at": "2027-03-10T03:00:00Z", "number": null,
        }]}),
    )
    .await;
    let found = content(&url).listening_parts(user, 3).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].source, LessonSource::AiMade);
    assert_eq!(found[0].level, Some(2));
    assert_eq!(
        paths.lock().unwrap().as_slice(),
        [format!(
            "/internal/v1/listening/parts?user_id={user}&part=3"
        )]
    );
    let (url, _) = serve(500, json!({})).await;
    assert_eq!(
        content(&url).listening_parts(user, 3).await,
        Err(ContentError::Unavailable)
    );
}

#[tokio::test]
async fn f07_r11_the_keyword_source_call_reads_the_sentences() {
    let (user, section, id) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let (url, paths) = serve(
        200,
        json!({"section_id": section, "version_id": id,
               "sentences": [{"id": id, "text": "The deposit."}]}),
    )
    .await;
    let found = content(&url)
        .keyword_source(user, section, 2)
        .await
        .unwrap();
    assert_eq!(found.sentences[0].text, "The deposit.");
    assert_eq!(
        paths.lock().unwrap().as_slice(),
        [format!(
            "/internal/v1/sections/{section}/keyword-source?user_id={user}&part=2"
        )]
    );
    for (status, error) in [
        (404, ContentError::NotFound),
        (503, ContentError::Unavailable),
    ] {
        let (url, _) = serve(status, json!({})).await;
        assert_eq!(
            content(&url).keyword_source(user, section, 2).await,
            Err(error)
        );
    }
}

#[tokio::test]
async fn f03_r01_the_attempt_summary_call_reads_the_attempt() {
    let (user, attempt, section) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let (url, paths) = serve(
        200,
        json!({"attempt_id": attempt, "mode": "practice", "skill": "listening",
               "state": "practicing", "section_id": section}),
    )
    .await;
    let found = practice(&url).attempt_summary(user, attempt).await.unwrap();
    assert_eq!(
        (found.mode.as_str(), found.section_id),
        ("practice", section)
    );
    assert_eq!(
        paths.lock().unwrap().as_slice(),
        [format!("/internal/v1/attempts/{attempt}?user_id={user}")]
    );
    for (status, error) in [
        (404, DetailError::NotFound),
        (403, DetailError::Unavailable),
        (503, DetailError::Unavailable),
    ] {
        let (url, _) = serve(status, json!({})).await;
        assert_eq!(
            practice(&url).attempt_summary(user, attempt).await,
            Err(error)
        );
    }
}
