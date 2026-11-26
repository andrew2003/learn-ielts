#![cfg(test)]

mod support;

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::thread;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use support::{database_url, identity_pool, provisioned_database};
use test_support::{Bind, Process, json_field, request, request_with_body, start_on_default_port};
use uuid::Uuid;

const EXE: &str = env!("CARGO_BIN_EXE_identity");
const JSON: (&str, &str) = ("content-type", "application/json");

/// Settings that point the service at `smtp` (a mailbox that is not there is fine for tests that
/// send no mail).
fn base_env(url: &str, smtp: Option<SocketAddr>) -> Vec<(String, String)> {
    let mut env = vec![("DATABASE_URL".to_owned(), url.to_owned())];
    if let Some(addr) = smtp {
        env.push(("SMTP_HOST".to_owned(), addr.ip().to_string()));
        env.push(("SMTP_PORT".to_owned(), addr.port().to_string()));
    }
    env
}

/// The smallest SMTP server that takes a mail: it says yes to everything and keeps the text.
struct FakeMailbox {
    addr: SocketAddr,
    mails: Arc<Mutex<Vec<String>>>,
}

impl FakeMailbox {
    fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let mails = Arc::new(Mutex::new(Vec::new()));
        let sink = mails.clone();
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let sink = sink.clone();
                thread::spawn(move || {
                    let _ = serve_smtp(stream, &sink);
                });
            }
        });
        Ok(Self { addr, mails })
    }

    /// The six digits in the first mail that arrived.
    fn code(&self) -> io::Result<String> {
        let mails = self.mails.lock().map_err(|_| io::Error::other("lock"))?;
        let mail = mails
            .first()
            .ok_or_else(|| io::Error::other("no mail arrived"))?;
        mail.split(|c: char| !c.is_ascii_digit())
            .find(|part| part.len() == 6)
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other("no code in the mail"))
    }
}

fn serve_smtp(stream: std::net::TcpStream, sink: &Mutex<Vec<String>>) -> io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    writer.write_all(b"220 localhost ready\r\n")?;
    let mut line = String::new();
    let mut data = String::new();
    let mut in_data = false;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if in_data {
            if line == ".\r\n" {
                in_data = false;
                if let Ok(mut mails) = sink.lock() {
                    mails.push(std::mem::take(&mut data));
                }
                writer.write_all(b"250 queued\r\n")?;
            } else {
                data.push_str(&line);
            }
            continue;
        }
        let command = line.trim().to_ascii_uppercase();
        if command.starts_with("EHLO") || command.starts_with("HELO") {
            writer.write_all(b"250 localhost\r\n")?;
        } else if command == "DATA" {
            in_data = true;
            writer.write_all(b"354 go ahead\r\n")?;
        } else if command == "QUIT" {
            writer.write_all(b"221 bye\r\n")?;
            return Ok(());
        } else {
            writer.write_all(b"250 ok\r\n")?;
        }
    }
}

fn start(env: &[(String, String)], bind: &str) -> io::Result<Process> {
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    Process::start_with_env(EXE, Bind::Value(bind), &[], &env)
}

#[tokio::test(flavor = "multi_thread")]
async fn health_returns_ok() {
    let db = provisioned_database().await;
    let env = base_env(&database_url(&db), None);
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let mut process = start(&env, "127.0.0.1:0")?;
        let addr = process.listening_addr()?;
        let health = request(addr, "GET", "/health")?;
        assert_eq!(health.status, 200);
        assert_eq!(health.header("content-type"), Some("application/json"));
        assert_eq!(health.body, r#"{"status":"ok"}"#);
        let ready = request(addr, "GET", "/ready")?;
        assert_eq!(ready.status, 200);
        let missing = request(addr, "GET", "/nothing")?;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.header("content-type"),
            Some("application/problem+json")
        );
        assert!(missing.header("x-trace-id").is_some());
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

#[test]
fn default_port_matches_contract() -> io::Result<()> {
    let finished = start_on_default_port(EXE, 8081)?;
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .ok_or_else(|| io::Error::other("no ERROR line"))?;
    assert_eq!(json_field(error, "addr").as_deref(), Some("127.0.0.1:8081"));
    assert_eq!(json_field(error, "service").as_deref(), Some("identity"));
    Ok(())
}

#[test]
fn t1_15_missing_database_url_stops_the_service_with_a_clear_line() -> io::Result<()> {
    let mut process = Process::start_with_env(EXE, Bind::Value("127.0.0.1:0"), &[], &[])?;
    let finished = process.finish()?;
    assert_eq!(finished.code, Some(1));
    let all = finished.stdout.join("\n");
    assert!(all.contains("DATABASE_URL is not set"), "{all}");
    assert!(!all.contains("listening\""), "{all}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn t1_15_keys_are_required_when_not_on_loopback() {
    let db = provisioned_database().await;
    let mut env = base_env(&database_url(&db), None);
    let without = env.clone();
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let finished = start(&without, "0.0.0.0:0")?.finish()?;
        assert_eq!(finished.code, Some(1));
        let all = finished.stdout.join("\n");
        assert!(all.contains("IDENTITY_SECRET_KEY must be set"), "{all}");
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();

    env.push(("IDENTITY_SECRET_KEY".to_owned(), STANDARD.encode([3u8; 32])));
    env.push(("INTERNAL_AUTH_KEY".to_owned(), STANDARD.encode([4u8; 32])));
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let mut process = start(&env, "0.0.0.0:0")?;
        let addr = process.listening_addr()?;
        let health = request(
            std::net::SocketAddr::from(([127, 0, 0, 1], addr.port())),
            "GET",
            "/health",
        )?;
        assert_eq!(health.status, 200);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();
}

/// The real binary, no NATS: the service serves, a code reaches the dev mailbox, a person signs
/// in, and the event waits in the outbox.
#[tokio::test(flavor = "multi_thread")]
async fn t1_15_start_without_nats_still_serves() {
    let db = provisioned_database().await;
    let mailbox = FakeMailbox::start().unwrap();
    let env = base_env(&database_url(&db), Some(mailbox.addr));
    let email = "binary.person@example.test";
    let result = tokio::task::spawn_blocking(move || -> io::Result<()> {
        let mut process = start(&env, "127.0.0.1:0")?;
        let addr = process.listening_addr()?;
        let key = Uuid::now_v7().to_string();
        let asked = request_with_body(
            addr,
            "POST",
            "/api/v1/auth/otp",
            &[JSON, ("Idempotency-Key", &key)],
            &format!(r#"{{"email":"{email}","locale":"en"}}"#),
        )?;
        assert_eq!(asked.status, 202, "{}", asked.body);
        let challenge: Value = serde_json::from_str(&asked.body).map_err(io::Error::other)?;
        let challenge_id = challenge["challenge_id"].as_str().unwrap_or_default().to_owned();
        let code = mailbox.code()?;
        let key = Uuid::now_v7().to_string();
        let verified = request_with_body(
            addr,
            "POST",
            "/api/v1/auth/otp/verify",
            &[JSON, ("Idempotency-Key", &key)],
            &format!(
                r#"{{"challenge_id":"{challenge_id}","code":"{code}","device":{{"name":"Test","platform":"web","app_version":"0"}}}}"#
            ),
        )?;
        assert_eq!(verified.status, 200, "{}", verified.body);
        let cookies = verified
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
            .count();
        assert_eq!(cookies, 2);
        Ok(())
    })
    .await
    .unwrap();
    result.unwrap();

    let pool = identity_pool(&db).await;
    let waiting: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE subject = 'identity.user.created.v1' AND published_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(waiting, 1, "the event waits in the outbox");
}
