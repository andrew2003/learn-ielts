use std::io;

use test_support::{json_field, request_to_new_process, start_on_default_port};

const EXE: &str = env!("CARGO_BIN_EXE_ai-media");

#[test]
fn health_returns_ok() -> io::Result<()> {
    let response = request_to_new_process(EXE, "GET", "/health")?;
    assert_eq!(response.status, 200);
    assert_eq!(response.header("content-type"), Some("application/json"));
    assert_eq!(response.body, r#"{"status":"ok"}"#);
    Ok(())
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
