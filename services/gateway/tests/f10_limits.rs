//! Part 2 of the gateway: request limits, one error shape, trace ids, the access log.
#![cfg(test)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::get as route_get;
use gateway::domain::rate::Rule;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::*;
use tokio::net::TcpListener;

fn otp(ip: &str) -> Req {
    post("/api/v1/auth/otp")
        .web()
        .header("x-test-ip", ip)
        .json(&json!({"email": "a@example.com"}))
}

#[tokio::test]
async fn f10_r03_rate_limits() {
    let harness = Harness::start().await;

    for call in 1..=20 {
        let reply = harness.send(otp("10.0.0.1")).await;
        assert_eq!(reply.status, 200, "call {call}");
    }
    let limited = harness.send(otp("10.0.0.1")).await;
    assert_eq!(limited.assert_problem(429), "RATE_LIMITED");
    assert_eq!(
        harness.send(otp("10.0.0.2")).await.status,
        200,
        "another address"
    );
    assert_eq!(harness.identity.requests().len(), 21);
    harness.clock.advance(2 * 3600);
    assert_eq!(
        harness.send(otp("10.0.0.1")).await.status,
        200,
        "the window moved"
    );

    let (a, b) = (Person::new(), Person::new());
    for call in 1..=300 {
        let reply = harness.send(harness.as_person(get("/api/v1/me"), a)).await;
        assert_eq!(reply.status, 200, "read {call}");
    }
    let limited = harness.send(harness.as_person(get("/api/v1/me"), a)).await;
    assert_eq!(limited.assert_problem(429), "RATE_LIMITED");
    assert_eq!(
        harness
            .send(harness.as_person(get("/api/v1/me"), b))
            .await
            .status,
        200,
        "another user"
    );
    let write = harness
        .send(
            harness
                .as_person(post("/api/v1/attempts"), a)
                .json(&json!({})),
        )
        .await;
    assert_eq!(write.status, 200, "writes have their own budget");
    harness.clock.advance(180);
    assert_eq!(
        harness
            .send(harness.as_person(get("/api/v1/me"), a))
            .await
            .status,
        200
    );

    for _ in 0..400 {
        assert_eq!(harness.send(get("/health")).await.status, 200);
    }
    assert_eq!(harness.send(get("/ready")).await.status, 200);
}

#[tokio::test]
async fn f10_r03_each_anonymous_route_has_its_own_budget() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        let one = Rule {
            limit: 1,
            window_ms: 60_000,
        };
        config.limits.otp_request = one;
        config.limits.otp_verify = one;
        config.limits.refresh = one;
        config.limits.anonymous_other = one;
    }))
    .await;
    for path in [
        "/api/v1/auth/otp",
        "/api/v1/auth/otp/verify",
        "/api/v1/auth/refresh",
    ] {
        let request = || post(path).web().header("x-test-ip", "10.0.0.9");
        assert_eq!(harness.send(request()).await.status, 200, "{path}");
        assert_eq!(
            harness.send(request()).await.assert_problem(429),
            "RATE_LIMITED",
            "{path}"
        );
    }
    let meta = || get("/api/v1/meta").header("x-test-ip", "10.0.0.9");
    assert_eq!(harness.send(meta()).await.status, 200);
    assert_eq!(
        harness.send(meta()).await.assert_problem(429),
        "RATE_LIMITED"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f10_r03_concurrent_calls_cannot_slip_under_the_limit() {
    let harness = Arc::new(
        Harness::start_with(Options::healthy().with(|config| {
            config.limits.user_read = Rule {
                limit: 100,
                window_ms: 60_000,
            };
        }))
        .await,
    );
    let person = Person::new();
    let mut tasks = Vec::new();
    for _ in 0..200 {
        let harness = harness.clone();
        tasks.push(tokio::spawn(async move {
            harness
                .send(harness.as_person(get("/api/v1/me"), person))
                .await
                .status
        }));
    }
    let mut passed = 0;
    let mut limited = 0;
    for task in tasks {
        match task.await.unwrap() {
            200 => passed += 1,
            429 => limited += 1,
            other => panic!("unexpected status {other}"),
        }
    }
    assert_eq!((passed, limited), (100, 100));
}

#[tokio::test]
async fn f10_r03_429_has_retry_after_and_trace_id() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        config.limits.user_read = Rule {
            limit: 1,
            window_ms: 60_000,
        };
    }))
    .await;
    let person = Person::new();
    assert_eq!(
        harness
            .send(harness.as_person(get("/api/v1/me"), person))
            .await
            .status,
        200
    );
    let limited = harness
        .send(harness.as_person(get("/api/v1/me"), person))
        .await;
    assert_eq!(limited.assert_problem(429), "RATE_LIMITED");
    let retry: u64 = limited.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=60).contains(&retry), "{retry}");
    let body = limited.json();
    assert_eq!(body["status"], 429);
    assert!(body["trace_id"].as_str().is_some_and(|id| !id.is_empty()));
    harness.clock.advance(i64::try_from(retry).unwrap() + 60);
    assert_eq!(
        harness
            .send(harness.as_person(get("/api/v1/me"), person))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn f10_r03_every_generated_error_is_problem_json() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        config.min_app_version = gateway::domain::version::Version::parse("1.0.0").unwrap();
        config.limits.anonymous_other = Rule {
            limit: 1,
            window_ms: 60_000,
        };
        config.set_url(gateway::domain::routes::Upstream::Learning, None);
    }))
    .await;
    let person = Person::new();
    let signed = |request: Req| harness.as_person(request, person);
    let cases: Vec<(u16, &str, Reply)> = vec![
        (
            404,
            "NOT_FOUND",
            harness.send(signed(get("/api/v1/nope"))).await,
        ),
        (
            401,
            "UNAUTHENTICATED",
            harness.send(get("/api/v1/me")).await,
        ),
        (
            403,
            "CSRF_REJECTED",
            harness.send(post("/api/v1/auth/otp")).await,
        ),
        (413, "PAYLOAD_TOO_LARGE", {
            let big = vec![b'x'; 1024 * 1024 + 1];
            harness
                .send(signed(post("/api/v1/attempts")).body(big))
                .await
        }),
        (
            426,
            "APP_TOO_OLD",
            harness
                .send(signed(get("/api/v1/me")).header("x-app-version", "0.1.0"))
                .await,
        ),
        (
            503,
            "UPSTREAM_UNAVAILABLE",
            harness.send(signed(get("/api/v1/cards/x"))).await,
        ),
        (
            405,
            "METHOD_NOT_ALLOWED",
            harness.send(post("/health")).await,
        ),
        (503, "ADMIN_LOCKED_STARTUP", {
            harness.identity.set_revoked(None);
            let fresh = Harness::start_with(
                Options::healthy()
                    .identity_list_down()
                    .with(|config| config.timeouts.startup_budget = Duration::from_millis(50)),
            )
            .await;
            let reply = fresh
                .send(fresh.as_person(get("/api/v1/admin/users"), person))
                .await;
            Reply {
                status: reply.status,
                headers: reply.headers.clone(),
                bytes: reply.bytes.clone(),
            }
        }),
    ];
    for (status, code, reply) in &cases {
        assert_eq!(reply.assert_problem(*status), *code);
    }
    assert_eq!(harness.send(get("/api/v1/meta")).await.status, 200);
    let limited = harness.send(get("/api/v1/meta")).await;
    assert_eq!(limited.assert_problem(429), "RATE_LIMITED");
}

#[tokio::test]
async fn f10_r03_a_panic_becomes_a_plain_500_problem() {
    let router = gateway::api::guard(Router::new().route(
        "/boom",
        route_get(|| async {
            if true {
                panic!("kaboom-secret-detail");
            }
            "unreachable"
        }),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    let reply = raw_request(addr, "GET", "/boom", &[]).await;
    assert_eq!(reply.assert_problem(500), "INTERNAL");
    assert!(!reply.text().contains("kaboom"), "{}", reply.text());
    server.abort();
}

#[tokio::test]
async fn f10_r03_access_log_has_no_secrets() {
    let (logs, _guard) = logs::capture();
    let harness = Harness::start().await;
    let person = Person::new();
    let token = harness.signer.token(person);
    let reply = harness
        .send(
            post("/api/v1/attempts/ID-MARKER-123/responses?email=secret%40example.com")
                .cookie("ielts_at", &token)
                .web()
                .header("x-test-ip", "10.9.9.9")
                .json(&json!({"essay": "BODY-MARKER-456", "email": "secret@example.com"})),
        )
        .await;
    assert_eq!(reply.status, 200);
    let unknown = harness.send(get("/api/v1/nope")).await;
    assert_eq!(unknown.status, 404);

    let text = logs.text();
    for forbidden in [
        token.as_str(),
        "secret%40example.com",
        "secret@example.com",
        "BODY-MARKER-456",
        "ID-MARKER-123",
        "ielts_at",
        "10.9.9.9",
        "authorization",
    ] {
        assert!(
            !text.contains(forbidden),
            "the log holds {forbidden:?}:\n{text}"
        );
    }
    let lines: Vec<Value> = logs
        .lines()
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|line: &Value| line["message"] == "request")
        .collect();
    assert_eq!(lines.len(), 2, "{text}");
    let first = &lines[0];
    let digest = Sha256::digest(person.user.to_string().as_bytes());
    let expected: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(first["user"], expected);
    assert_eq!(first["method"], "POST");
    assert_eq!(first["group"], "practice");
    assert_eq!(first["status"], 200);
    assert!(first["duration_ms"].is_u64());
    assert_eq!(first["trace_id"], reply.header("x-trace-id").unwrap());
    assert_eq!(lines[1]["user"], "-");
    assert_eq!(lines[1]["group"], "unknown");
    assert_eq!(lines[1]["status"], 404);
}
