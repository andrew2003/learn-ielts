#![cfg(test)]

use std::io;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::Request;
use common::auth::InternalKey;
use common::db::{Service, ServiceCredential};
use common::events::{Outbox, SystemClock, UuidV7Generator};
use learning::app::{AppState, router};
use learning::content::fake::FakeContent;
use learning::lock::ExamLock;
use learning::practice::fake::FakePractice;
use serde_json::Value;
use test_support::{Bind, Process, json_field, request, start_on_default_port};
use tower::ServiceExt;

use crate::support;

const EXE: &str = env!("CARGO_BIN_EXE_learning");

#[tokio::test]
async fn f09_r01_service_serves_health_and_ready_and_a_problem_404() {
    let db = support::Db::new().await;
    let clock = Arc::new(SystemClock);
    let ids = Arc::new(UuidV7Generator);
    let practice = Arc::new(FakePractice::new());
    let app = router(Arc::new(AppState {
        pool: db.pool.clone(),
        clock: clock.clone(),
        ids: ids.clone(),
        internal_key: InternalKey::development(),
        outbox: Outbox::with_sources(Service::Learning, clock.clone(), ids),
        practice: practice.clone(),
        content: Arc::new(FakeContent::new()),
        lock: Arc::new(ExamLock::new(clock, practice)),
        ai_media: Arc::new(learning::ai_media::Unconfigured),
        identity: Arc::new(learning::identity::Unconfigured),
        speller: Default::default(),
        translate_wait: std::time::Duration::from_secs(1),
        youglish_allowed: true,
    }));
    let get = |path: &'static str| {
        let app = app.clone();
        async move {
            let response = app
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status().as_u16();
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
            (
                status,
                content_type,
                String::from_utf8_lossy(&bytes).into_owned(),
            )
        }
    };
    let (status, _, body) = get("/health").await;
    assert_eq!((status, body.as_str()), (200, r#"{"status":"ok"}"#));
    let (status, _, body) = get("/ready").await;
    assert_eq!(status, 200, "{body}");
    let (status, content_type, body) = get("/api/v1/nothing").await;
    assert_eq!(status, 404);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    let json: Value = serde_json::from_str(&body).unwrap();
    assert!(
        json["trace_id"].as_str().is_some_and(|id| !id.is_empty()),
        "{body}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r01_the_binary_starts_and_answers_health() {
    let db = support::Db::new().await;
    let url = db.db.url_for(
        Service::Learning.account(),
        &ServiceCredential::development(Service::Learning).password,
    );
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let env = [("DATABASE_URL", url.as_str())];
        let mut process = Process::start_with_env(EXE, Bind::Value("127.0.0.1:0"), &[], &env)?;
        let addr = process.listening_addr()?;
        let health = request(addr, "GET", "/health")?;
        assert_eq!(health.status, 200);
        assert_eq!(health.body, r#"{"status":"ok"}"#);
        let ready = request(addr, "GET", "/ready")?;
        assert_eq!(ready.status, 200, "{}", ready.body);
        let missing = request(addr, "GET", "/api/v1/nothing")?;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.header("content-type"),
            Some("application/problem+json")
        );
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[test]
fn f09_r01_default_port_matches_contract() -> io::Result<()> {
    let finished = start_on_default_port(EXE, 8084)?;
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .ok_or_else(|| io::Error::other("no ERROR line"))?;
    assert_eq!(json_field(error, "addr").as_deref(), Some("127.0.0.1:8084"));
    assert_eq!(json_field(error, "service").as_deref(), Some("learning"));
    Ok(())
}

#[test]
fn f09_r01_missing_database_url_is_named_and_an_open_bind_needs_the_key() -> io::Result<()> {
    let mut process = Process::start_with_env(EXE, Bind::Value("127.0.0.1:0"), &[], &[])?;
    let finished = process.finish()?;
    assert_eq!(finished.code, Some(1));
    let text = finished.stdout.join("\n");
    assert!(text.contains("DATABASE_URL"), "{text}");

    let env = [(
        "DATABASE_URL",
        "postgres://learning:secret-pass-9@127.0.0.1:1/none",
    )];
    let mut process = Process::start_with_env(EXE, Bind::Value("0.0.0.0:0"), &[], &env)?;
    let finished = process.finish()?;
    assert_eq!(finished.code, Some(1));
    let text = finished.stdout.join("\n");
    assert!(text.contains("INTERNAL_AUTH_KEY"), "{text}");
    assert!(!text.contains("secret-pass-9"), "{text}");
    Ok(())
}
