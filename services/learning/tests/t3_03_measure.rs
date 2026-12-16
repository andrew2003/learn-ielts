//! Times a large dictionary import and a spelling suggestion after it. It is run by hand, with a
//! generated or a real file, and prints what it measured:
//!
//! `MEASURE_INPUT=<enwiktionary file> MEASURE_LEVELS=<cefr-j file> MEASURE_WORD=<misspelled word>
//! cargo test --release -p learning --test integration t3_03_measure -- --ignored --nocapture`

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::auth::{InternalClaims, InternalKey, Role};
use common::db::{Service, ServiceCredential};
use common::events::{Clock, SystemClock};
use test_support::postgres::percent_encode;
use uuid::Uuid;

use crate::support;

/// The service started for the lookups; it is stopped even when a check fails.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A program of this crate, pointed at the throwaway database and at nothing else.
fn program(path: &str, database_url: &str) -> Command {
    let mut command = Command::new(path);
    command.env("DATABASE_URL", database_url);
    for name in [
        "DATABASE_ADMIN_URL",
        "NATS_URL",
        "INTERNAL_AUTH_KEY",
        "PRACTICE_URL",
        "CONTENT_URL",
        "AI_MEDIA_URL",
    ] {
        command.env_remove(name);
    }
    command
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, run by hand with its input files"]
async fn f07_r02_import_and_suggestion_times() {
    let input = std::env::var("MEASURE_INPUT").unwrap();
    let levels = std::env::var("MEASURE_LEVELS").unwrap();
    let typed = std::env::var("MEASURE_WORD").unwrap();
    let db = support::Db::new().await;
    let url = db.db.url_for(
        Service::Learning.account(),
        &ServiceCredential::development(Service::Learning).password,
    );
    let size = "SELECT pg_database_size(current_database())";
    println!("database before: {} bytes", db.count(size).await);

    for (label, source, file) in [
        ("first import", "enwiktionary", &input),
        ("second import", "enwiktionary", &input),
        ("level list", "cefr-j", &levels),
    ] {
        let started = Instant::now();
        let out = program(env!("CARGO_BIN_EXE_learning-dictionary"), &url)
            .args(["import", "--source", source, file])
            .output()
            .unwrap();
        println!(
            "{label}: {:.1} s, database {} bytes, {}{}",
            started.elapsed().as_secs_f64(),
            db.count(size).await,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.status.success(), "{label} failed");
    }

    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let _server = Server(
        program(env!("CARGO_BIN_EXE_learning"), &url)
            .env("BIND_ADDR", address.to_string())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let health = format!("http://{address}/health");
    for _ in 0..100 {
        if client.get(&health).send().await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    for label in ["first lookup after the import", "next lookup"] {
        let claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), SystemClock.now())
                .with_user(
                    Uuid::now_v7(),
                    Uuid::now_v7(),
                    Uuid::now_v7(),
                    vec![Role::Learner],
                    vec![],
                );
        let token = InternalKey::development().sign(&claims).unwrap();
        let started = Instant::now();
        let reply = client
            .get(format!(
                "http://{address}/api/v1/dictionary/lookup?q={}",
                percent_encode(&typed)
            ))
            .header("X-Internal-Auth", token)
            .send()
            .await
            .unwrap();
        let status = reply.status();
        let body = String::from_utf8_lossy(&reply.bytes().await.unwrap()).into_owned();
        println!(
            "{label}: {:.0} ms, {status}, {body:.200}",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}
