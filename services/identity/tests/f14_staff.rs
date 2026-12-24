#![cfg(test)]

//! Staff sign-in, two-step sign-in and confirming again.

mod support;

use std::collections::BTreeSet;

use common::auth::{Role, STEP_UP_TTL_SECS};
use serde_json::{Value, json};
use support::{Harness, Reply, SignedIn, get, post, totp};
use time::Duration;
use uuid::Uuid;

const SETUP: &str = "/api/v1/auth/2fa/setup";
const VERIFY: &str = "/api/v1/auth/2fa/verify";
const RECOVERY: &str = "/api/v1/auth/2fa/recovery";
const STEP_UP: &str = "/api/v1/auth/step-up";
const STATUS: &str = "/api/v1/auth/2fa";

async fn send_code(harness: &Harness, signed: &SignedIn, path: &str, code: &str) -> Reply {
    harness
        .send(harness.as_staff(post(path).fresh_key().json(&json!({"code": code})), signed))
        .await
}

async fn recover(harness: &Harness, signed: &SignedIn, code: &str) -> Reply {
    harness
        .send(
            harness.as_staff(
                post(RECOVERY)
                    .fresh_key()
                    .json(&json!({"recovery_code": code})),
                signed,
            ),
        )
        .await
}

async fn status(harness: &Harness, signed: &SignedIn) -> Value {
    let reply = harness.send(harness.as_staff(get(STATUS), signed)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// A wrong code that is certainly not one of the three accepted ones.
fn wrong_code(harness: &Harness, secret: &[u8]) -> String {
    let near: BTreeSet<String> = [-30, 0, 30]
        .into_iter()
        .map(|shift| totp(secret, harness.now() + Duration::seconds(shift)))
        .collect();
    (0..)
        .map(|number| format!("{number:06}"))
        .find(|code| !near.contains(code))
        .unwrap()
}

fn mfa_of(harness: &Harness, access: &str) -> bool {
    harness
        .verifier()
        .verify(access, harness.now())
        .unwrap()
        .mfa
}

async fn users(harness: &Harness) -> i64 {
    harness.count("SELECT count(*) FROM users").await
}

#[tokio::test]
async fn f14_r07_staff_code_never_creates_an_account() {
    let harness = Harness::new().await;
    let learner = harness.sign_in("learner@example.test").await;
    let locked = harness.make_staff("locked@example.test", "admin").await;
    sqlx::query("UPDATE users SET status = 'locked' WHERE id = $1")
        .bind(locked)
        .execute(&harness.pool)
        .await
        .unwrap();
    let before = users(&harness).await;

    for email in [
        "unknown@example.test",
        "learner@example.test",
        "locked@example.test",
    ] {
        let asked = harness.request_staff_otp(email).await;
        assert_eq!(asked.status, 202, "{email}: {}", asked.text());
        let keys: BTreeSet<String> = asked.json().as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            ["challenge_id", "expires_in", "resend_after"]
                .map(str::to_owned)
                .into(),
            "{email}"
        );
        let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
        let code = harness.mailer.last_code_for(email).unwrap();

        let refused = harness.verify(&challenge, &code).await;

        assert_eq!(refused.status, 422, "{email}: {}", refused.text());
        assert_eq!(refused.code(), "OTP_INVALID", "{email}");
        harness.clock.advance(61);
    }

    assert_eq!(users(&harness).await, before, "no account was made");
    assert_eq!(
        status_code(&harness, &learner).await,
        403,
        "the learner account stays a learner"
    );
}

async fn status_code(harness: &Harness, signed: &SignedIn) -> u16 {
    harness
        .send(harness.as_staff(get(STATUS), signed))
        .await
        .status
}

#[tokio::test]
async fn f14_r07_staff_sign_in_opens_the_staff_account() {
    let harness = Harness::new().await;
    let email = "both@example.test";
    let learner = harness.sign_in(email).await;
    let staff_id = harness.make_staff(email, "admin").await;

    let staff = harness.sign_in_staff(email).await;

    assert_eq!(staff.caller.user_id, staff_id);
    assert_eq!(staff.body["user"]["roles"], json!(["admin"]));
    assert!(!mfa_of(&harness, &staff.access));
    let again = harness.sign_in(email).await;
    assert_eq!(again.caller.user_id, learner.caller.user_id);

    let bad = harness
        .send(
            post("/api/v1/auth/otp")
                .fresh_key()
                .json(&json!({"email": email, "locale": "en", "account": "admin"})),
        )
        .await;
    assert_eq!(bad.status, 422, "{}", bad.text());
    assert_eq!(bad.json()["errors"][0]["field"], "account");
}

#[tokio::test]
async fn f14_r07_two_factor_is_for_staff_only() {
    let harness = Harness::new().await;
    let learner = harness.sign_in("learner@example.test").await;

    let requests = [
        get(STATUS),
        post(SETUP).fresh_key(),
        post(VERIFY).fresh_key().json(&json!({"code": "000000"})),
        post(RECOVERY)
            .fresh_key()
            .json(&json!({"recovery_code": "abcd-efgh-ijkl"})),
        post(STEP_UP).fresh_key().json(&json!({"code": "000000"})),
    ];
    for request in requests {
        let reply = harness.send(harness.as_user(request, learner.caller)).await;

        assert_eq!(reply.status, 403, "{}", reply.text());
        assert_eq!(reply.code(), "FORBIDDEN");
    }
    let anonymous = harness.send(get(STATUS)).await;
    assert_eq!(anonymous.status, 401);
    let forged_role = harness
        .send(harness.as_roles(get(STATUS), learner.caller, &[Role::Admin], false))
        .await;
    assert_eq!(
        forged_role.status, 403,
        "a role does not make a staff account"
    );
}

#[tokio::test]
async fn f14_r07_writes_of_two_factor_need_a_key() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;

    for request in [
        post(SETUP),
        post(VERIFY).json(&json!({"code": "000000"})),
        post(RECOVERY).json(&json!({"recovery_code": "abcd-efgh-ijkl"})),
        post(STEP_UP).json(&json!({"code": "000000"})),
    ] {
        let reply = harness.send(harness.as_staff(request, &staff)).await;

        assert_eq!(reply.status, 400, "{}", reply.text());
        assert_eq!(reply.code(), "IDEMPOTENCY_KEY_REQUIRED");
    }
}

#[tokio::test]
async fn f14_r07_a_staff_member_turns_two_factor_on() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;
    assert_eq!(
        status(&harness, &staff).await,
        json!({"enabled": false, "verified": false})
    );

    let first = harness
        .send(harness.as_staff(post(SETUP).fresh_key(), &staff))
        .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let url = first.json()["otpauth_url"].as_str().unwrap().to_owned();
    assert!(
        url.starts_with("otpauth://totp/Learn%20IELTS:admin%40example.test?secret="),
        "{url}"
    );
    assert!(url.ends_with("&issuer=Learn%20IELTS"), "{url}");
    let replaced = support::secret_of(&url);
    assert_eq!(replaced.len(), 20);
    let second = harness
        .send(harness.as_staff(post(SETUP).fresh_key(), &staff))
        .await;
    let secret = support::secret_of(second.json()["otpauth_url"].as_str().unwrap());
    assert_ne!(secret, replaced, "a secret that was never used is replaced");
    assert_eq!(status(&harness, &staff).await["enabled"], false);

    let wrong = send_code(&harness, &staff, VERIFY, &wrong_code(&harness, &secret)).await;
    assert_eq!(wrong.status, 422, "{}", wrong.text());
    assert_eq!(wrong.code(), "TOTP_INVALID");

    let done = send_code(&harness, &staff, VERIFY, &totp(&secret, harness.now())).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let codes: BTreeSet<String> = done.json()["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(codes.len(), 10, "ten different recovery codes");
    for code in &codes {
        let parts: Vec<&str> = code.split('-').collect();
        assert_eq!(parts.len(), 3, "{code}");
        assert!(
            parts.iter().all(|part| part.len() == 4
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())),
            "{code}"
        );
    }
    let access = done.cookie("ielts_at").unwrap();
    assert!(mfa_of(&harness, &access));
    assert!(done.cookie("ielts_rt").is_none(), "the session goes on");
    assert_eq!(
        status(&harness, &staff).await,
        json!({"enabled": true, "verified": true})
    );

    let again = harness
        .send(harness.as_staff(post(SETUP).fresh_key(), &staff))
        .await;
    assert_eq!(again.status, 409, "{}", again.text());
    assert_eq!(again.code(), "ALREADY_ENABLED");

    let refreshed = harness.refresh_with(&staff.refresh).await;
    assert_eq!(refreshed.status, 200, "{}", refreshed.text());
    assert!(mfa_of(&harness, &refreshed.cookie("ielts_at").unwrap()));

    let other = harness.sign_in_staff("admin@example.test").await;
    assert!(
        !mfa_of(&harness, &other.access),
        "a new session starts again"
    );
    assert_eq!(
        status(&harness, &other).await,
        json!({"enabled": true, "verified": false})
    );
    let passed = send_code(&harness, &other, VERIFY, &totp(&secret, harness.now())).await;
    assert_eq!(passed.status, 200, "{}", passed.text());
    assert_eq!(
        passed.json()["recovery_codes"],
        json!([]),
        "shown only once"
    );
    assert!(mfa_of(&harness, &passed.cookie("ielts_at").unwrap()));

    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_enc FROM staff_totp")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert!(
        !stored.windows(secret.len()).any(|window| window == secret),
        "the secret is encrypted at rest"
    );
    let kept: Vec<Vec<u8>> = sqlx::query_scalar("SELECT code_hmac FROM staff_recovery_codes")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    assert_eq!(kept.len(), 10);
    assert!(kept.iter().all(|hmac| hmac.len() == 32));
    assert_eq!(
        harness.audit_rows().await,
        [(
            "user.2fa_enabled".to_owned(),
            Some(staff.caller.user_id),
            "admin".to_owned(),
            staff.caller.user_id.to_string(),
        )]
    );
}

#[tokio::test]
async fn f14_r07_a_code_works_once() {
    let harness = Harness::new().await;
    let staff = harness.staff("mod@example.test", "moderator").await;
    let two_factor = harness.enable_two_factor(&staff).await;
    let secret = two_factor.secret;

    let code = totp(&secret, harness.now());
    let first = send_code(&harness, &staff, STEP_UP, &code).await;
    assert_eq!(first.status, 200, "{}", first.text());
    for path in [VERIFY, STEP_UP] {
        let again = send_code(&harness, &staff, path, &code).await;
        assert_eq!(again.status, 422, "{path}: {}", again.text());
        assert_eq!(again.code(), "TOTP_INVALID");
    }
    let older = totp(&secret, harness.now() - Duration::seconds(30));
    let older = send_code(&harness, &staff, VERIFY, &older).await;
    assert_eq!(older.status, 422, "a step before the last used one");

    harness.clock.advance(90);
    let code = totp(&secret, harness.now());
    let (left, right) = tokio::join!(
        send_code(&harness, &staff, VERIFY, &code),
        send_code(&harness, &staff, VERIFY, &code),
    );
    let mut outcomes = [left.status, right.status];
    outcomes.sort_unstable();
    assert_eq!(outcomes, [200, 422]);
}

#[tokio::test]
async fn f14_r07_a_slow_or_fast_phone_clock_is_accepted_by_one_step() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;
    let secret = harness.enable_two_factor(&staff).await.secret;

    for (shift, accepted) in [(-60, false), (60, false), (-30, true), (30, true)] {
        harness.clock.advance(120);
        let code = totp(&secret, harness.now() + Duration::seconds(shift));
        let reply = send_code(&harness, &staff, VERIFY, &code).await;
        assert_eq!(reply.status == 200, accepted, "{shift}: {}", reply.text());
    }
}

#[tokio::test]
async fn f14_r07_five_wrong_codes_wait() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;
    let two_factor = harness.enable_two_factor(&staff).await;
    let secret = two_factor.secret;

    let wrong = wrong_code(&harness, &secret);
    for attempt in 1..=4 {
        let reply = send_code(&harness, &staff, VERIFY, &wrong).await;
        assert_eq!(reply.status, 422, "{attempt}: {}", reply.text());
    }
    let fifth = send_code(&harness, &staff, VERIFY, &wrong).await;
    assert_eq!(fifth.status, 429, "{}", fifth.text());
    assert_eq!(fifth.code(), "RATE_LIMITED");
    assert_eq!(fifth.header("retry-after").as_deref(), Some("600"));

    harness.clock.advance(60);
    let right = totp(&secret, harness.now());
    for path in [VERIFY, STEP_UP] {
        let reply = send_code(&harness, &staff, path, &right).await;
        assert_eq!(reply.status, 429, "{path}: {}", reply.text());
        assert_eq!(reply.header("retry-after").as_deref(), Some("540"));
    }
    let reply = recover(&harness, &staff, &two_factor.recovery_codes[0]).await;
    assert_eq!(reply.status, 429, "{}", reply.text());

    harness.clock.advance(540);
    let after = send_code(&harness, &staff, VERIFY, &totp(&secret, harness.now())).await;
    assert_eq!(after.status, 200, "{}", after.text());
}

#[tokio::test]
async fn f14_r07_wrong_codes_count_for_ten_minutes_across_the_three_calls() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;
    let secret = harness.enable_two_factor(&staff).await.secret;

    for _ in 0..4 {
        let reply = send_code(&harness, &staff, VERIFY, &wrong_code(&harness, &secret)).await;
        assert_eq!(reply.status, 422);
    }
    harness.clock.advance(601);
    for _ in 0..2 {
        let reply = send_code(&harness, &staff, VERIFY, &wrong_code(&harness, &secret)).await;
        assert_eq!(reply.status, 422, "old mistakes are forgotten");
    }
    for _ in 0..2 {
        let reply = recover(&harness, &staff, "aaaa-aaaa-aaaa").await;
        assert_eq!(reply.status, 422, "{}", reply.text());
    }
    let fifth = send_code(&harness, &staff, STEP_UP, &wrong_code(&harness, &secret)).await;
    assert_eq!(fifth.status, 429, "{}", fifth.text());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f14_r07_wrong_codes_sent_together_are_all_counted() {
    let harness = std::sync::Arc::new(Harness::new().await);
    let staff = std::sync::Arc::new(harness.staff("admin@example.test", "admin").await);
    let secret = harness.enable_two_factor(&staff).await.secret;
    let wrong = wrong_code(&harness, &secret);

    let calls: Vec<_> = (0..10)
        .map(|_| {
            let (harness, staff, wrong) = (harness.clone(), staff.clone(), wrong.clone());
            tokio::spawn(async move { send_code(&harness, &staff, VERIFY, &wrong).await.status })
        })
        .collect();
    let mut outcomes = Vec::new();
    for call in calls {
        outcomes.push(call.await.unwrap());
    }

    assert_eq!(outcomes.iter().filter(|status| **status == 422).count(), 4);
    assert_eq!(outcomes.iter().filter(|status| **status == 429).count(), 6);
}

#[tokio::test]
async fn f14_r07_a_recovery_code_works_once() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;
    let before = recover(&harness, &staff, "aaaa-aaaa-aaaa").await;
    assert_eq!(before.status, 422, "two-step sign-in is not on yet");
    let codes = harness.enable_two_factor(&staff).await.recovery_codes;
    let session = harness.sign_in_staff("admin@example.test").await;

    let used = recover(&harness, &session, &codes[0]).await;

    assert_eq!(used.status, 204, "{}", used.text());
    assert!(mfa_of(&harness, &used.cookie("ielts_at").unwrap()));
    assert_eq!(status(&harness, &session).await["verified"], true);
    let again = recover(&harness, &session, &codes[0]).await;
    assert_eq!(again.status, 422, "{}", again.text());
    assert_eq!(again.code(), "TOTP_INVALID");

    let typed = codes[1].replace('-', " ").to_uppercase();
    let loosely = recover(&harness, &session, &typed).await;
    assert_eq!(loosely.status, 204, "{}", loosely.text());

    let actions = harness.audit_actions().await;
    assert_eq!(
        actions,
        [
            "user.2fa_enabled",
            "user.2fa_recovery_used",
            "user.2fa_recovery_used"
        ]
    );
}

#[tokio::test]
async fn f14_r07_step_up_needs_a_session_that_passed_two_factor() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;
    let secret = harness.enable_two_factor(&staff).await.secret;
    let fresh = harness.sign_in_staff("admin@example.test").await;

    let refused = send_code(&harness, &fresh, STEP_UP, &totp(&secret, harness.now())).await;
    assert_eq!(refused.status, 403, "{}", refused.text());
    assert_eq!(refused.code(), "TWO_FACTOR_REQUIRED");

    let wrong = send_code(&harness, &staff, STEP_UP, &wrong_code(&harness, &secret)).await;
    assert_eq!(wrong.status, 422, "{}", wrong.text());
    assert_eq!(wrong.code(), "TOTP_INVALID");

    let given = send_code(&harness, &staff, STEP_UP, &totp(&secret, harness.now())).await;
    assert_eq!(given.status, 200, "{}", given.text());
    let token = given.json()["step_up_token"].as_str().unwrap().to_owned();
    let claims = harness
        .verifier()
        .verify_step_up(&token, harness.now())
        .unwrap();
    assert_eq!(claims.sub, staff.caller.user_id);
    assert_eq!(claims.sid, staff.caller.session_id);
    assert_eq!(claims.exp - claims.iat, STEP_UP_TTL_SECS);
    assert_eq!(
        given.json()["expires_at"],
        time::OffsetDateTime::from_unix_timestamp(claims.exp)
            .unwrap()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    );
    assert!(harness.verifier().verify(&token, harness.now()).is_err());
    assert!(
        harness
            .verifier()
            .verify_step_up(&staff.access, harness.now())
            .is_err()
    );
}

#[tokio::test]
async fn f14_r07_two_step_bodies_are_closed() {
    let harness = Harness::new().await;
    let staff = harness.staff("admin@example.test", "admin").await;

    for (path, body, field) in [
        (VERIFY, json!({"code": "12345"}), "code"),
        (VERIFY, json!({"code": "12345a"}), "code"),
        (VERIFY, json!({}), "code"),
        (
            VERIFY,
            json!({"code": "123456", "user_id": Uuid::now_v7()}),
            "user_id",
        ),
        (STEP_UP, json!({"code": 123456}), "code"),
        (
            RECOVERY,
            json!({"recovery_code": "a".repeat(41)}),
            "recovery_code",
        ),
    ] {
        let reply = harness
            .send(harness.as_staff(post(path).fresh_key().json(&body), &staff))
            .await;

        assert_eq!(reply.status, 422, "{path} {body}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field, "{path} {body}");
    }
}
