#![cfg(test)]

use crate::support;

use std::io;

use common::db::{Service, ServiceCredential};
use test_support::env::require_env;
use test_support::{Bind, Process, json_field, request, start_on_default_port};

const EXE: &str = env!("CARGO_BIN_EXE_content");

struct Settings {
    database_url: String,
    endpoint: String,
    bucket: String,
}

async fn settings() -> (support::Db, Settings) {
    let db = support::Db::new().await;
    let settings = Settings {
        database_url: db.db.url_for(
            Service::Content.account(),
            &ServiceCredential::development(Service::Content).password,
        ),
        endpoint: require_env("S3_ENDPOINT").unwrap(),
        bucket: require_env("S3_TEST_BUCKET").unwrap(),
    };
    (db, settings)
}

fn env_of(settings: &Settings) -> Vec<(&str, &str)> {
    vec![
        ("DATABASE_URL", settings.database_url.as_str()),
        ("S3_ENDPOINT", settings.endpoint.as_str()),
        ("S3_BUCKET", settings.bucket.as_str()),
    ]
}

fn start(env: &[(&str, &str)], bind: &str) -> io::Result<Process> {
    Process::start_with_env(EXE, Bind::Value(bind), &[], env)
}

#[tokio::test(flavor = "multi_thread")]
async fn health_returns_ok() {
    let (_db, settings) = settings().await;
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let env = env_of(&settings);
        let mut process = start(&env, "127.0.0.1:0")?;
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
        let unsigned = request(addr, "POST", "/api/v1/uploads")?;
        assert_eq!(unsigned.status, 401);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[test]
fn default_port_matches_contract() -> io::Result<()> {
    let finished = start_on_default_port(EXE, 8082)?;
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .ok_or_else(|| io::Error::other("no ERROR line"))?;
    assert_eq!(json_field(error, "addr").as_deref(), Some("127.0.0.1:8082"));
    assert_eq!(json_field(error, "service").as_deref(), Some("content"));
    Ok(())
}

#[test]
fn a_missing_setting_stops_the_service_with_a_line_that_names_it() -> io::Result<()> {
    let finished = start(&[], "127.0.0.1:0")?.finish()?;
    assert_eq!(finished.code, Some(1));
    let all = finished.stdout.join("\n");
    assert!(all.contains("DATABASE_URL is not set"), "{all}");
    assert!(!all.contains("listening\""), "{all}");

    let finished = start(
        &[("DATABASE_URL", "postgres://content:x@127.0.0.1/db")],
        "127.0.0.1:0",
    )?
    .finish()?;
    let all = finished.stdout.join("\n");
    assert!(all.contains("S3_ENDPOINT is not set"), "{all}");

    let finished = start(
        &[
            ("DATABASE_URL", "postgres://content:x@127.0.0.1/db"),
            ("S3_ENDPOINT", "http://127.0.0.1:1"),
        ],
        "127.0.0.1:0",
    )?
    .finish()?;
    let all = finished.stdout.join("\n");
    assert!(all.contains("S3_BUCKET is not set"), "{all}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_internal_key_is_required_when_not_on_loopback() {
    let (_db, settings) = settings().await;
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let env = env_of(&settings);
        let finished = start(&env, "0.0.0.0:0")?.finish()?;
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
async fn start_without_nats_still_serves() {
    let (_db, settings) = settings().await;
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let env = env_of(&settings);
        let mut process = start(&env, "127.0.0.1:0")?;
        let addr = process.listening_addr()?;
        assert_eq!(request(addr, "GET", "/health")?.status, 200);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}
