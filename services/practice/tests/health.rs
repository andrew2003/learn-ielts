use std::io;

use common::db::{Service, ServiceCredential};
use test_support::{Bind, Process, json_field, request, start_on_default_port};

mod support;

const EXE: &str = env!("CARGO_BIN_EXE_practice");

#[tokio::test(flavor = "multi_thread")]
async fn health_returns_ok() {
    let db = support::Db::new().await;
    let url = db.db.url_for(
        Service::Practice.account(),
        &ServiceCredential::development(Service::Practice).password,
    );
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let env = [("DATABASE_URL", url.as_str())];
        let mut process = Process::start_with_env(EXE, Bind::Value("127.0.0.1:0"), &[], &env)?;
        let addr = process.listening_addr()?;
        let health = request(addr, "GET", "/health")?;
        assert_eq!(health.status, 200);
        assert_eq!(health.header("content-type"), Some("application/json"));
        assert_eq!(health.body, r#"{"status":"ok"}"#);
        let ready = request(addr, "GET", "/ready")?;
        assert_eq!(ready.status, 200, "{}", ready.body);
        let missing = request(addr, "GET", "/nothing")?;
        assert_eq!(missing.status, 404);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[test]
fn default_port_matches_contract() -> io::Result<()> {
    let finished = start_on_default_port(EXE, 8083)?;
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .ok_or_else(|| io::Error::other("no ERROR line"))?;
    assert_eq!(json_field(error, "addr").as_deref(), Some("127.0.0.1:8083"));
    assert_eq!(json_field(error, "service").as_deref(), Some("practice"));
    Ok(())
}
