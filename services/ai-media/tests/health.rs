#![cfg(test)]

mod support;

use std::io;

use common::db::{Service, ServiceCredential};
use test_support::temp_dir::TempDir;
use test_support::{Bind, Process, json_field, request, start_on_default_port};

const EXE: &str = env!("CARGO_BIN_EXE_ai-media");

fn database_url(db: &support::Db) -> String {
    db.db.url_for(
        Service::AiMedia.account(),
        &ServiceCredential::development(Service::AiMedia).password,
    )
}

fn start(env: &[(&str, &str)], bind: &str) -> io::Result<Process> {
    Process::start_with_env(EXE, Bind::Value(bind), &[], env)
}

#[tokio::test(flavor = "multi_thread")]
async fn health_returns_ok() {
    let db = support::Db::new().await;
    let url = database_url(&db);
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let mut process = start(&[("DATABASE_URL", url.as_str())], "127.0.0.1:0")?;
        let addr = process.listening_addr()?;
        let health = request(addr, "GET", "/health")?;
        assert_eq!(health.status, 200);
        assert_eq!(health.header("content-type"), Some("application/json"));
        assert_eq!(health.body, r#"{"status":"ok"}"#);
        let ready = request(addr, "GET", "/ready")?;
        assert_eq!(ready.status, 200, "{}", ready.body);
        let missing = request(addr, "GET", "/nothing")?;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.header("content-type"),
            Some("application/problem+json")
        );
        let unsigned = request(addr, "POST", "/internal/v1/jobs")?;
        assert_eq!(unsigned.status, 401);
        let unsigned_read = request(
            addr,
            "GET",
            "/api/v1/jobs/0192f2a0-0000-7000-8000-000000000001",
        )?;
        assert_eq!(unsigned_read.status, 401);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[test]
fn default_port_matches_contract() -> io::Result<()> {
    let finished = start_on_default_port(EXE, 8085)?;
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .ok_or_else(|| io::Error::other("no ERROR line"))?;
    assert_eq!(json_field(error, "addr").as_deref(), Some("127.0.0.1:8085"));
    assert_eq!(json_field(error, "service").as_deref(), Some("ai-media"));
    Ok(())
}

#[test]
fn a_missing_setting_stops_the_service_with_a_line_that_names_it() -> io::Result<()> {
    let finished = start(&[], "127.0.0.1:0")?.finish()?;
    assert_eq!(finished.code, Some(1));
    let all = finished.stdout.join("\n");
    assert!(all.contains("DATABASE_URL is not set"), "{all}");
    assert!(!all.contains("listening\""), "{all}");
    Ok(())
}

#[test]
fn live_mode_with_a_host_that_is_not_declared_stops_before_any_call() -> io::Result<()> {
    let finished = start(
        &[
            ("AI_MEDIA_MODE", "live"),
            ("ANTHROPIC_BASE_URL", "https://example.com"),
        ],
        "127.0.0.1:0",
    )?
    .finish()?;
    assert_eq!(finished.code, Some(1));
    let all = finished.stdout.join("\n");
    assert!(
        all.contains("ANTHROPIC_BASE_URL names a host that is not allowed"),
        "{all}"
    );
    assert!(!all.contains("example.com"), "{all}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_internal_key_is_required_when_not_on_loopback() {
    let db = support::Db::new().await;
    let url = database_url(&db);
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let finished = start(&[("DATABASE_URL", url.as_str())], "0.0.0.0:0")?.finish()?;
        assert_eq!(finished.code, Some(1));
        let all = finished.stdout.join("\n");
        assert!(all.contains("INTERNAL_AUTH_KEY must be set"), "{all}");
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_profile_file_stops_the_service_and_names_task_and_field() {
    let db = support::Db::new().await;
    let url = database_url(&db);
    let dir = TempDir::new("ai-media-profiles").unwrap();
    let file = dir
        .write(
            "profiles.json",
            r#"{"profiles": [{"task": "import.ocr", "version": 1, "provider": "SECRET-PROVIDER",
                "model": "m", "prompt_version": 1}]}"#,
        )
        .unwrap();
    let path = file.display().to_string();
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let finished = start(
            &[
                ("DATABASE_URL", url.as_str()),
                ("AI_PROFILES_FILE", path.as_str()),
            ],
            "127.0.0.1:0",
        )?
        .finish()?;
        assert_eq!(finished.code, Some(1));
        let all = finished.stdout.join("\n");
        assert!(
            all.contains("import.ocr") && all.contains("provider"),
            "{all}"
        );
        assert!(!all.contains("SECRET-PROVIDER"), "{all}");
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn start_without_nats_still_serves() {
    let db = support::Db::new().await;
    let url = database_url(&db);
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let mut process = start(&[("DATABASE_URL", url.as_str())], "127.0.0.1:0")?;
        let addr = process.listening_addr()?;
        assert_eq!(request(addr, "GET", "/health")?.status, 200);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}
