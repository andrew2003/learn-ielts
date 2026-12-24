//! Part 1 of the gateway: routing, identity claims, token check, start-up, CSRF, app version.
#![cfg(test)]

mod support;

use std::time::Duration;

use axum::http::Method;
use common::auth::{InternalClaims, Role};
use common::events::Clock;
use serde_json::json;
use support::*;

fn check_internal_claims(harness: &Harness, token: &str, person: Person) -> InternalClaims {
    let claims = internal_key().verify(token, harness.clock.now()).unwrap();
    assert_eq!(claims.iss, "gateway");
    assert_eq!(
        claims.user(),
        Some((person.user, person.session, person.device))
    );
    claims
}

#[tokio::test]
async fn f10_r03_client_supplied_identity_headers_are_dropped() {
    let harness = Harness::start().await;
    let person = Person::new();
    let hostile_trace = "0192f3c0-0000-7000-8000-000000000000";
    let request = harness
        .as_person(get("/api/v1/me"), person)
        .header("X-User-Id", "0192f1a0-0000-7000-8000-000000000001")
        .header("x-user-roles", "admin")
        .header("X-Internal-Auth", "forged")
        .header("X-Internal-Anything", "1")
        .header("X-Trace-Id", hostile_trace);
    let reply = harness.send(request).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let seen = harness.identity.last();
    assert_eq!(seen.header("x-user-id"), None);
    assert_eq!(seen.header("x-user-roles"), None);
    assert_eq!(seen.header("x-internal-anything"), None);
    let internal = seen.headers_named("x-internal-auth");
    assert_eq!(internal.len(), 1, "{internal:?}");
    assert_ne!(internal[0], "forged");
    let claims = check_internal_claims(&harness, &internal[0], person);
    let trace = seen.header("x-trace-id").unwrap();
    assert_ne!(trace, hostile_trace);
    assert_eq!(claims.trace_id, trace);
    assert_eq!(reply.header("x-trace-id").as_deref(), Some(trace.as_str()));
}

#[tokio::test]
async fn f10_r03_forged_headers_on_public_route_do_not_authenticate() {
    let harness = Harness::start().await;
    let request = post("/api/v1/auth/otp")
        .web()
        .header("X-User-Id", "0192f1a0-0000-7000-8000-000000000001")
        .header("X-Internal-Auth", "forged")
        .json(&json!({"email": "a@example.com"}));
    let reply = harness.send(request).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let seen = harness.identity.last();
    assert_eq!(seen.header("x-user-id"), None);
    assert_eq!(seen.header("x-internal-auth"), None);
    assert!(seen.header("x-trace-id").is_some());
}

#[tokio::test]
async fn f10_r03_internal_paths_are_404_from_outside() {
    let harness = Harness::start().await;
    let token = harness.signer.token(Person::new());
    let targets = [
        "/internal/v1/jwks",
        "/internal",
        "/INTERNAL/v1/x",
        "//internal/v1/jwks",
        "/api/v1/../internal/v1/jwks",
        "/api/v1/%2e%2e/internal",
        "/api/v1/%2E%2E/internal",
        "/api/v1/me%2f..%2f..%2finternal",
        "/api/v1/me\\..\\internal",
        "/api/v1/me%5c..%5cinternal",
        "/api/v1/me%00",
        "/api/v1/me/../../../internal/v1/jwks",
        "/api/v1/me/%2e%2e/%2e%2e/internal/v1/jwks",
        "/api/v1/me/..%2f..%2finternal",
        "/api/v1/me//devices",
        "/api/v1/me/a%5Cb",
        "/api/v1/me/a%00b",
        "/internal/v1/sessions/revoked?since_minutes=15",
    ];
    for target in targets {
        for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
            for signed_in in [false, true] {
                let bearer = format!("Bearer {token}");
                let extra: Vec<(&str, &str)> = if signed_in {
                    vec![
                        ("Authorization", bearer.as_str()),
                        ("X-Requested-With", "ielts-web"),
                    ]
                } else {
                    vec![("X-Requested-With", "ielts-web")]
                };
                let reply = harness.raw(method, target, &extra).await;
                assert_eq!(
                    reply.assert_problem(404),
                    "NOT_FOUND",
                    "{method} {target} signed_in={signed_in}"
                );
            }
        }
    }
    assert_eq!(harness.counts(), [0; 5]);
    assert_eq!(harness.identity.bad_internal_calls(), 0);
}

#[tokio::test]
async fn f10_r03_routing_table_longest_match() {
    let harness = Harness::start().await;
    let person = Person::new();
    let table: [(&str, Option<usize>); 14] = [
        ("/api/v1/auth/otp", Some(0)),
        ("/api/v1/me/devices", Some(0)),
        ("/api/v1/admin/users/1", Some(0)),
        ("/api/v1/admin/content/tests", Some(1)),
        ("/api/v1/tests/1", Some(1)),
        ("/api/v1/attempts/x", Some(2)),
        ("/api/v1/attempts/x/diagnoses", Some(3)),
        ("/api/v1/attempts/x/responses", Some(2)),
        ("/api/v1/sync/attempts", Some(2)),
        ("/api/v1/sync/cards", Some(3)),
        ("/api/v1/jobs/1", Some(4)),
        ("/api/v1/admin/audit/learning", Some(3)),
        ("/api/v1/nope", None),
        ("/api/v1/answers", None),
    ];
    for (path, owner) in table {
        let before = harness.counts();
        let request = if path.starts_with("/api/v1/admin/") {
            harness.as_admin(get(path), person)
        } else if path == "/api/v1/auth/otp" {
            post(path).web()
        } else {
            harness.as_person(get(path), person)
        };
        let reply = harness.send(request).await;
        let after = harness.counts();
        match owner {
            Some(index) => {
                assert_eq!(reply.status, 200, "{path}: {}", reply.text());
                for (position, (b, a)) in before.iter().zip(after.iter()).enumerate() {
                    let expected = usize::from(position == index);
                    assert_eq!(a - b, expected, "{path} went to service {position}");
                }
            }
            None => {
                assert_eq!(reply.assert_problem(404), "NOT_FOUND", "{path}");
                assert_eq!(before, after, "{path}");
            }
        }
    }
}

#[tokio::test]
async fn f10_r03_token_rules() {
    let (logs, _guard) = logs::capture();
    let harness = Harness::start().await;
    let person = Person::new();
    let good = harness.signer.token(person);
    let kid = common::auth::AccessTokenSigner::from_seed([1; 32])
        .kid()
        .to_owned();

    let none_alg = {
        use base64::Engine;
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let header = url.encode(format!(r#"{{"alg":"none","typ":"JWT","kid":"{kid}"}}"#));
        let claims =
            serde_json::to_string(&harness.signer.claims(person, vec![Role::Learner])).unwrap();
        format!("{header}.{}.", url.encode(claims))
    };
    let hs256 = internal_key()
        .sign(&common::auth::InternalClaims::for_service(
            "learn-ielts-identity",
            "t",
            harness.clock.now(),
        ))
        .unwrap();
    let mut flipped = good.clone();
    let last = flipped.pop().unwrap();
    flipped.push(if last == 'A' { 'B' } else { 'A' });
    let other_key = Signer::new(2, harness.clock.clone()).token(person);
    let mut wrong_issuer = harness.signer.claims(person, vec![Role::Learner]);
    wrong_issuer.iss = "someone-else".to_owned();
    let wrong_issuer = harness.signer.token_for(&wrong_issuer);
    let expired = {
        let early = harness.signer.token(person);
        harness.clock.advance(700);
        early
    };

    let bad = [
        ("no token", None),
        ("garbage", Some("abc.def.ghi".to_owned())),
        ("empty", Some(String::new())),
        ("alg none", Some(none_alg)),
        ("HS256", Some(hs256)),
        ("bad signature", Some(flipped)),
        ("another key", Some(other_key)),
        ("wrong issuer", Some(wrong_issuer)),
        ("expired", Some(expired)),
    ];
    for (name, token) in bad {
        let mut request = get("/api/v1/me");
        if let Some(token) = &token {
            request = request.bearer(token);
        }
        let reply = harness.send(request).await;
        assert_eq!(reply.assert_problem(401), "UNAUTHENTICATED", "{name}");
    }
    assert!(harness.identity.requests().is_empty());

    let fresh = harness.signer.token(person);
    let by_bearer = harness.send(get("/api/v1/me").bearer(&fresh)).await;
    assert_eq!(by_bearer.status, 200);
    let by_cookie = harness
        .send(get("/api/v1/me").cookie("ielts_at", &fresh))
        .await;
    assert_eq!(by_cookie.status, 200);
    assert_eq!(harness.identity.requests().len(), 2);

    let text = logs.text();
    assert!(!text.contains(&fresh), "the token reached the logs");
    assert!(!text.contains("ielts_at"), "the cookie reached the logs");
}

#[tokio::test]
async fn f10_r03_revoked_session_is_blocked_also_after_restart() {
    let revoked = Person::new();
    let other_device = revoked.other_device();
    let live = other_device.other_device();
    let harness = Harness::start_with(Options::healthy().revoked(revoked, 300)).await;

    let reply = harness
        .send(harness.as_person(get("/api/v1/me"), revoked))
        .await;
    assert_eq!(reply.assert_problem(401), "SESSION_REVOKED");
    assert!(harness.identity.requests().is_empty());
    let reply = harness
        .send(harness.as_person(get("/api/v1/me"), other_device))
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(harness.identity.requests().len(), 1);

    let auth = harness.app.state().auth.clone();
    assert!(!auth.is_revoked(live.session));
    assert!(auth.is_revoked(revoked.session));
    harness.clock.advance(300);
    assert!(
        auth.is_revoked(revoked.session),
        "revoked 600 s ago is still inside the window of 660 s"
    );
    harness.clock.advance(100);
    auth.drop_expired();
    assert!(
        !auth.is_revoked(revoked.session),
        "the entry is dropped once its tokens are dead"
    );
}

#[tokio::test]
async fn f10_r03_session_revoked_event_blocks_live() {
    let harness = Harness::start_with(Options::healthy().with_nats()).await;
    let broker = harness.broker().await;
    let person = Person::new();
    let other_device = person.other_device();
    for who in [person, other_device] {
        let reply = harness
            .send(harness.as_person(get("/api/v1/me"), who))
            .await;
        assert_eq!(reply.status, 200);
    }
    broker
        .publish(
            "identity.session.revoked.v1",
            Some(person.user),
            uuid::Uuid::now_v7(),
            &json!({"user_id": person.user, "session_id": person.session, "device_id": person.device}),
        )
        .await;
    eventually("the revoked session is refused", || async {
        harness
            .send(harness.as_person(get("/api/v1/me"), person))
            .await
            .status
            == 401
    })
    .await;
    let still = harness
        .send(harness.as_person(get("/api/v1/me"), other_device))
        .await;
    assert_eq!(still.status, 200, "the other device keeps working");
}

#[tokio::test]
async fn f10_r03_identity_down_at_start_closes_admin_only() {
    let harness = Harness::start_with(
        Options::healthy()
            .identity_list_down()
            .with(|config| config.timeouts.startup_budget = Duration::from_millis(150)),
    )
    .await;
    let person = Person::new();
    for method in [Method::GET, Method::POST, Method::DELETE] {
        let request = Req::new(method.clone(), "/api/v1/admin/users")
            .bearer(&harness.signer.token(person))
            .web();
        let reply = harness.send(request).await;
        assert_eq!(
            reply.assert_problem(503),
            "ADMIN_LOCKED_STARTUP",
            "{method}"
        );
        assert_eq!(reply.header("retry-after").as_deref(), Some("5"));
    }
    let nested = harness
        .send(get("/api/v1/admin/nonsense/deeper").bearer(&harness.signer.token(person)))
        .await;
    assert_eq!(nested.assert_problem(503), "ADMIN_LOCKED_STARTUP");
    assert!(harness.identity.requests().is_empty());

    let learner = harness
        .send(harness.as_person(get("/api/v1/me"), person))
        .await;
    assert_eq!(learner.status, 200, "{}", learner.text());

    let not_ready = harness.send(get("/ready")).await;
    assert_eq!(not_ready.assert_problem(503), "NOT_READY");
    let errors = not_ready.json()["errors"].clone();
    assert_eq!(
        errors,
        json!([{"field": "revocation_list", "code": "FAILED"}])
    );
    assert!(harness.identity.list_calls() >= 1);

    harness.identity.set_revoked(Some(vec![]));
    harness.wait_for_list().await;
    let admin = harness
        .send(harness.as_admin(get("/api/v1/admin/users"), person))
        .await;
    assert_eq!(admin.status, 200, "{}", admin.text());
    let ready = harness.send(get("/ready")).await;
    assert_eq!(ready.status, 200);
    assert_eq!(
        ready.json(),
        json!({"status": "ok", "checks": {"identity_keys": "ok", "revocation_list": "ok"}})
    );
}

#[tokio::test]
async fn f10_r03_no_keys_means_503_for_signed_in_routes() {
    let harness = Harness::start_with(
        Options::healthy()
            .identity_keys_down()
            .with(|config| config.timeouts.startup_budget = Duration::from_millis(100)),
    )
    .await;
    let person = Person::new();
    let token = harness.signer.token(person);
    let reply = harness.send(get("/api/v1/me").bearer(&token)).await;
    assert_eq!(reply.assert_problem(503), "AUTH_UNAVAILABLE");
    assert_eq!(reply.header("retry-after").as_deref(), Some("5"));
    let public = harness
        .send(
            post("/api/v1/auth/otp")
                .web()
                .json(&json!({"email": "a@example.com"})),
        )
        .await;
    assert_eq!(public.status, 200);
    let meta = harness.send(get("/api/v1/meta")).await;
    assert_eq!(meta.status, 200);
    let ready = harness.send(get("/ready")).await;
    assert_eq!(ready.assert_problem(503), "NOT_READY");
    assert_eq!(
        ready.json()["errors"],
        json!([{"field": "identity_keys", "code": "FAILED"}])
    );

    harness.identity.set_jwks(Some(harness.signer.jwks()));
    eventually("keys are loaded after identity recovers", || async {
        harness.send(get("/api/v1/me").bearer(&token)).await.status == 200
    })
    .await;
}

#[tokio::test]
async fn f10_r03_unknown_kid_refreshes_keys_once() {
    let harness = Harness::start().await;
    harness.wait_for_list().await;
    let person = Person::new();
    let rotated = Signer::new(2, harness.clock.clone());
    let rejected = harness
        .send(get("/api/v1/me").bearer(&rotated.token(person)))
        .await;
    assert_eq!(rejected.assert_problem(401), "UNAUTHENTICATED");

    harness.clock.advance(31);
    let mut both = harness.signer.jwks();
    both.keys.extend(rotated.jwks().keys);
    harness.identity.set_jwks(Some(both));
    let calls = harness.identity.jwks_calls();
    let accepted = harness
        .send(get("/api/v1/me").bearer(&rotated.token(person)))
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    assert_eq!(harness.identity.jwks_calls(), calls + 1);

    let stranger = Signer::new(3, harness.clock.clone());
    harness.clock.advance(31);
    let calls = harness.identity.jwks_calls();
    for _ in 0..50 {
        let reply = harness
            .send(get("/api/v1/me").bearer(&stranger.token(person)))
            .await;
        assert_eq!(reply.status, 401);
    }
    assert!(
        harness.identity.jwks_calls() <= calls + 1,
        "50 unknown keys caused {} fetches",
        harness.identity.jwks_calls() - calls
    );
}

#[tokio::test]
async fn f10_r03_csrf_rules() {
    let harness = Harness::start().await;
    let body = json!({"email": "a@example.com"});
    let no_header = harness.send(post("/api/v1/auth/otp").json(&body)).await;
    assert_eq!(no_header.assert_problem(403), "CSRF_REJECTED");
    assert!(harness.identity.requests().is_empty());

    let no_cookie = harness
        .send(
            post("/api/v1/auth/otp")
                .header("x-requested-with", "ielts-web")
                .json(&body),
        )
        .await;
    assert_eq!(no_cookie.status, 200);

    let wrong_value = harness
        .send(
            post("/api/v1/auth/otp")
                .header("x-requested-with", "other")
                .json(&body),
        )
        .await;
    assert_eq!(wrong_value.assert_problem(403), "CSRF_REJECTED");

    let with_cookie = |origin: Option<&str>| {
        let mut request = post("/api/v1/auth/refresh")
            .header("x-requested-with", "ielts-web")
            .cookie("ielts_rt", "opaque");
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        request
    };
    let missing = harness.send(with_cookie(None)).await;
    assert_eq!(missing.assert_problem(403), "CSRF_REJECTED");
    let foreign = harness.send(with_cookie(Some("http://evil.example"))).await;
    assert_eq!(foreign.assert_problem(403), "CSRF_REJECTED");
    let lookalike = harness
        .send(with_cookie(Some("http://127.0.0.1.evil.example:5173")))
        .await;
    assert_eq!(lookalike.assert_problem(403), "CSRF_REJECTED");
    let allowed = harness
        .send(with_cookie(Some("http://127.0.0.1:5173")))
        .await;
    assert_eq!(allowed.status, 200);

    let person = Person::new();
    let bearer_write = harness
        .send(
            harness
                .as_person(post("/api/v1/attempts"), person)
                .json(&json!({})),
        )
        .await;
    assert_eq!(bearer_write.status, 200, "{}", bearer_write.text());
    let read_with_cookie = harness
        .send(get("/api/v1/me").cookie("ielts_at", &harness.signer.token(person)))
        .await;
    assert_eq!(read_with_cookie.status, 200);
    let cookie_write_without_header = harness
        .send(
            post("/api/v1/attempts")
                .cookie("ielts_at", &harness.signer.token(person))
                .header("origin", "http://127.0.0.1:5173"),
        )
        .await;
    assert_eq!(
        cookie_write_without_header.assert_problem(403),
        "CSRF_REJECTED"
    );
}

#[tokio::test]
async fn f13_r07_old_app_gets_426_except_rescue_paths() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        config.min_app_version = gateway::domain::version::Version::parse("0.2.0").unwrap();
    }))
    .await;
    let person = Person::new();
    let old = |request: Req| {
        harness
            .as_person(request, person)
            .header("x-app-version", "0.1.0")
    };

    let refused = [
        (Method::POST, "/api/v1/attempts"),
        (Method::GET, "/api/v1/me"),
        (Method::POST, "/api/v1/attempts/x/answers"),
    ];
    for (method, path) in refused {
        let reply = harness.send(old(Req::new(method.clone(), path))).await;
        assert_eq!(reply.assert_problem(426), "APP_TOO_OLD", "{method} {path}");
    }
    assert_eq!(harness.counts(), [0; 5]);

    let rescued = [
        (Method::GET, "/api/v1/meta", false),
        (Method::POST, "/api/v1/auth/refresh", true),
        (Method::POST, "/api/v1/sync/attempts", false),
        (Method::GET, "/api/v1/attempts/x", false),
        (Method::POST, "/api/v1/attempts/x/claim", false),
        (Method::POST, "/api/v1/attempts/x/heartbeat", false),
        (Method::POST, "/api/v1/attempts/x/submit", false),
        (Method::POST, "/api/v1/attempts/x/leave", false),
        (Method::PUT, "/api/v1/attempts/x/responses", false),
        (Method::PUT, "/api/v1/attempts/x/annotations", false),
        (Method::POST, "/api/v1/attempts/x/events", false),
    ];
    for (method, path, public_write) in rescued {
        let mut request = old(Req::new(method.clone(), path));
        if public_write {
            request = Req::new(method.clone(), path)
                .web()
                .header("x-app-version", "0.1.0");
        }
        let reply = harness.send(request).await;
        assert_eq!(reply.status, 200, "{method} {path}: {}", reply.text());
    }

    let current = harness
        .send(
            harness
                .as_person(get("/api/v1/me"), person)
                .header("x-app-version", "0.2.0"),
        )
        .await;
    assert_eq!(current.status, 200);
    let newer = harness
        .send(
            harness
                .as_person(get("/api/v1/me"), person)
                .header("x-app-version", "0.10.0"),
        )
        .await;
    assert_eq!(newer.status, 200, "0.10.0 is newer than 0.2.0");
    let web = harness
        .send(harness.as_person(get("/api/v1/me"), person))
        .await;
    assert_eq!(web.status, 200, "no header is the current web app");
    let invalid = harness
        .send(
            harness
                .as_person(get("/api/v1/me"), person)
                .header("x-app-version", "abc"),
        )
        .await;
    assert_eq!(invalid.assert_problem(400), "APP_VERSION_INVALID");
}

#[tokio::test]
async fn f10_r03_oversized_body_and_upstream_failures() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        config.timeouts.total = Duration::from_millis(400);
    }))
    .await;
    let person = Person::new();
    let too_big = vec![b'x'; 1024 * 1024 + 1];
    let reply = harness
        .send(
            harness
                .as_person(post("/api/v1/attempts"), person)
                .body(too_big),
        )
        .await;
    assert_eq!(reply.assert_problem(413), "PAYLOAD_TOO_LARGE");
    assert!(harness.practice.requests().is_empty());
    let fits = vec![b'x'; 1024 * 1024];
    let reply = harness
        .send(
            harness
                .as_person(post("/api/v1/attempts"), person)
                .body(fits),
        )
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(harness.practice.last().body.len(), 1024 * 1024);

    let unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead = unused.local_addr().unwrap();
    drop(unused);
    drop(harness);

    let down = Harness::start_with(Options::healthy().with(move |config| {
        config.set_url(
            gateway::domain::routes::Upstream::Practice,
            Some(format!("http://{dead}")),
        );
        config.set_url(gateway::domain::routes::Upstream::Learning, None);
        config.timeouts.total = Duration::from_millis(400);
    }))
    .await;
    let reply = down
        .send(down.as_person(get("/api/v1/attempts/x"), person))
        .await;
    assert_eq!(reply.assert_problem(503), "UPSTREAM_UNAVAILABLE");
    assert_eq!(reply.header("retry-after").as_deref(), Some("2"));
    let unconfigured = down
        .send(down.as_person(get("/api/v1/cards/x"), person))
        .await;
    assert_eq!(unconfigured.assert_problem(503), "UPSTREAM_UNAVAILABLE");
}

#[tokio::test]
async fn f10_r03_upstream_that_never_answers_is_a_timeout() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_addr = silent.local_addr().unwrap();
    let accepted = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = silent.accept().await {
            held.push(stream);
        }
    });
    let harness = Harness::start_with(Options::healthy().with(move |config| {
        config.set_url(
            gateway::domain::routes::Upstream::Content,
            Some(format!("http://{silent_addr}")),
        );
        config.timeouts.total = Duration::from_millis(300);
    }))
    .await;
    let person = Person::new();
    let reply = harness
        .send(harness.as_person(get("/api/v1/tests/x"), person))
        .await;
    assert_eq!(reply.assert_problem(503), "UPSTREAM_TIMEOUT");
    assert_eq!(reply.header("retry-after").as_deref(), Some("2"));
    accepted.abort();
}

#[tokio::test]
async fn f10_r03_a_large_answer_is_streamed_not_buffered() {
    use axum::body::Body;
    use axum::response::IntoResponse;
    use futures_util::stream;

    let harness = Harness::start().await;
    let (first_sent, mut first_seen) = tokio::sync::mpsc::unbounded_channel::<()>();
    let gate = std::sync::Arc::new(tokio::sync::Notify::new());
    let release = gate.clone();
    harness.content.set_responder(move |_| {
        let first_sent = first_sent.clone();
        let release = release.clone();
        let chunks = stream::unfold(0u8, move |step| {
            let first_sent = first_sent.clone();
            let release = release.clone();
            async move {
                match step {
                    0 => Some((Ok::<_, std::io::Error>(vec![b'a'; 1024 * 1024]), 1)),
                    1 => {
                        let _ = first_sent.send(());
                        release.notified().await;
                        Some((Ok(vec![b'b'; 4 * 1024 * 1024]), 2))
                    }
                    _ => None,
                }
            }
        });
        Body::from_stream(chunks).into_response()
    });
    let person = Person::new();
    let mut stream = harness
        .open_stream(harness.as_person(get("/api/v1/tests/big"), person))
        .await;
    assert_eq!(stream.status, 200);
    first_seen.recv().await.unwrap();
    let first = stream.read_chunk().await.expect("no first chunk");
    assert!(
        !first.is_empty(),
        "the first bytes arrive before the last are sent"
    );
    gate.notify_one();
    let mut total = first.len();
    while let Some(chunk) = stream.read_chunk().await {
        total += chunk.len();
    }
    assert_eq!(total, 5 * 1024 * 1024);
}

#[tokio::test]
async fn f10_r03_cookies_pass_both_ways() {
    let harness = Harness::start().await;
    harness.identity.set_responder(|_| {
        use axum::response::IntoResponse;
        let mut response = axum::Json(json!({"ok": true})).into_response();
        let headers = response.headers_mut();
        headers.append(
            "set-cookie",
            "ielts_at=aaa; Path=/; Max-Age=600; HttpOnly; Secure; SameSite=Lax"
                .parse()
                .unwrap(),
        );
        headers.append(
            "set-cookie",
            "ielts_rt=bbb; Path=/api/v1/auth; Max-Age=2592000; HttpOnly; Secure; SameSite=Lax"
                .parse()
                .unwrap(),
        );
        headers.insert("x-internal-leak", "1".parse().unwrap());
        response
    });
    let reply = harness
        .send(
            post("/api/v1/auth/refresh")
                .header("x-requested-with", "ielts-web")
                .header("origin", "http://127.0.0.1:5173")
                .header("cookie", "ielts_rt=old; other=1"),
        )
        .await;
    assert_eq!(reply.status, 200);
    let cookies: Vec<String> = reply
        .headers
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(cookies.len(), 2, "{cookies:?}");
    assert!(cookies[0].starts_with("ielts_at=aaa; Path=/; Max-Age=600; HttpOnly; Secure"));
    assert!(cookies[1].starts_with("ielts_rt=bbb; Path=/api/v1/auth"));
    assert_eq!(reply.header("x-internal-leak"), None);
    assert_eq!(
        harness.identity.last().header("cookie").as_deref(),
        Some("ielts_rt=old; other=1")
    );
}

#[tokio::test]
async fn f10_r03_ready_and_meta() {
    let harness = Harness::start().await;
    harness.wait_for_list().await;
    let health = harness.send(get("/health")).await;
    assert_eq!(health.status, 200);
    assert_eq!(
        health.header("content-type").as_deref(),
        Some("application/json")
    );
    assert_eq!(health.json(), json!({"status": "ok"}));

    let ready = harness.send(get("/ready")).await;
    assert_eq!(ready.status, 200);
    assert_eq!(
        ready.json(),
        json!({"status": "ok", "checks": {"identity_keys": "ok", "revocation_list": "ok"}})
    );

    let meta = harness.send(get("/api/v1/meta")).await;
    assert_eq!(meta.status, 200);
    let body = meta.json();
    let mut keys: Vec<&str> = body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["flags", "maintenance", "min_app_version", "server_time"]
    );
    assert_eq!(body["min_app_version"], "0.0.0");
    assert_eq!(body["maintenance"], json!({"enabled": false}));
    assert_eq!(body["flags"], json!({}));
    assert!(
        body["server_time"]
            .as_str()
            .unwrap()
            .starts_with("2027-01-15T08:00:00")
    );
    assert!(
        harness.counts() == [0; 5],
        "meta is answered by the gateway"
    );

    let post_meta = harness.send(post("/api/v1/meta").web()).await;
    assert_eq!(post_meta.assert_problem(405), "METHOD_NOT_ALLOWED");
    let post_health = harness.send(post("/health")).await;
    assert_eq!(post_health.assert_problem(405), "METHOD_NOT_ALLOWED");
}

#[tokio::test]
async fn f10_r03_ready_reports_a_missing_broker_and_serves_on() {
    let unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead = unused.local_addr().unwrap();
    drop(unused);
    let harness = Harness::start_with(
        Options::healthy().with(move |config| config.nats_url = Some(format!("nats://{dead}"))),
    )
    .await;
    harness.wait_for_list().await;
    let ready = harness.send(get("/ready")).await;
    assert_eq!(ready.assert_problem(503), "NOT_READY");
    assert_eq!(
        ready.json()["errors"],
        json!([{"field": "nats", "code": "FAILED"}])
    );
    let reply = harness
        .send(harness.as_person(get("/api/v1/me"), Person::new()))
        .await;
    assert_eq!(reply.status, 200, "learners are served without the broker");
}

#[tokio::test]
async fn f10_r03_user_a_token_never_reads_user_b() {
    let harness = std::sync::Arc::new(Harness::start().await);
    let (a, b) = (Person::new(), Person::new());
    let mut tasks = Vec::new();
    for round in 0..20 {
        for (who, person) in [("a", a), ("b", b)] {
            let harness = harness.clone();
            tasks.push(tokio::spawn(async move {
                let request =
                    harness.as_person(get(&format!("/api/v1/me?who={who}&n={round}")), person);
                harness.send(request).await.status
            }));
        }
    }
    for task in tasks {
        assert_eq!(task.await.unwrap(), 200);
    }
    let seen = harness.identity.requests();
    assert_eq!(seen.len(), 40);
    for request in seen {
        let token = request.header("x-internal-auth").unwrap();
        let claims = internal_key().verify(&token, harness.clock.now()).unwrap();
        let (user, session, device) = claims.user().unwrap();
        let expected = if request.path_and_query.contains("who=a") {
            a
        } else {
            b
        };
        assert_eq!(
            (user, session, device),
            (expected.user, expected.session, expected.device)
        );
    }
}

#[test]
fn f10_r03_start_refuses_a_public_bind_without_origins() {
    use test_support::{Bind, Process, json_field};

    let exe = env!("CARGO_BIN_EXE_gateway");
    let key = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode([9u8; 32])
    };
    let finished = Process::start_with_env(
        exe,
        Bind::Value("0.0.0.0:0"),
        &[],
        &[("INTERNAL_AUTH_KEY", key.as_str())],
    )
    .unwrap()
    .finish()
    .unwrap();
    assert_eq!(finished.code, Some(1));
    let error = finished
        .stdout
        .iter()
        .find(|line| json_field(line, "level").as_deref() == Some("ERROR"))
        .expect("no ERROR line");
    assert!(error.contains("ALLOWED_ORIGINS"), "{error}");
    assert!(!error.contains(&key), "{error}");
}
