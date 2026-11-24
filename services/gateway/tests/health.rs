use std::io;

use test_support::{Bind, Process, json_field, request_to_new_process, start_on_default_port};

const EXE: &str = env!("CARGO_BIN_EXE_gateway");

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
    let finished = start_on_default_port(EXE, 8080)?;
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .ok_or_else(|| io::Error::other("no ERROR line"))?;
    assert_eq!(json_field(error, "addr").as_deref(), Some("127.0.0.1:8080"));
    assert_eq!(json_field(error, "service").as_deref(), Some("gateway"));
    Ok(())
}

#[test]
fn invalid_bind_address_exits() -> io::Result<()> {
    for value in ["abc", ""] {
        let finished = Process::start(EXE, Bind::Value(value))?.finish()?;
        assert_eq!(finished.code, Some(1), "value {value:?}");
        let errors: Vec<&String> = finished
            .stdout
            .iter()
            .filter(|line| json_field(line, "level").as_deref() == Some("ERROR"))
            .collect();
        assert_eq!(errors.len(), 1, "value {value:?}");
        assert!(errors[0].contains("BIND_ADDR"));
        assert_eq!(
            json_field(errors[0], "service").as_deref(),
            Some("gateway"),
            "value {value:?}"
        );
        let output = finished.stdout.iter().chain(&finished.stderr);
        for line in output {
            assert!(!line.contains("panicked"), "{line}");
            if !value.is_empty() {
                assert!(!line.contains(value), "{line}");
            }
        }
    }
    Ok(())
}

#[test]
fn unknown_path_is_404() -> io::Result<()> {
    let response = request_to_new_process(EXE, "GET", "/nope")?;
    assert_eq!(response.status, 404);
    Ok(())
}

#[test]
fn health_rejects_post() -> io::Result<()> {
    let response = request_to_new_process(EXE, "POST", "/health")?;
    assert_eq!(response.status, 405);
    Ok(())
}

#[test]
fn log_is_json() -> io::Result<()> {
    let mut process = Process::start(EXE, Bind::Value("127.0.0.1:0"))?;
    let line = process.listening_line()?;
    assert!(line.starts_with('{') && line.ends_with('}'), "{line}");
    assert_eq!(json_field(&line, "level").as_deref(), Some("INFO"));
    assert_eq!(json_field(&line, "service").as_deref(), Some("gateway"));
    let addr = json_field(&line, "addr").ok_or_else(|| io::Error::other("no addr"))?;
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");
    assert!(!addr.ends_with(":0"), "{addr}");
    let timestamp =
        json_field(&line, "timestamp").ok_or_else(|| io::Error::other("no timestamp"))?;
    assert!(timestamp.ends_with('Z'), "{timestamp}");
    Ok(())
}
