#![cfg(test)]

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::problem::code;
use futures_util::future::join_all;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{Harness, ZeroRandom, post};
use uuid::Uuid;

fn keys_of(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

async fn challenge_for(harness: &Harness, email: &str) -> (String, String) {
    let asked = harness.request_otp(email).await;
    assert_eq!(asked.status, 202, "{}", asked.text());
    let id = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    (id, harness.mailer.last_code_for(email).unwrap())
}

fn wrong_code(right: &str) -> String {
    if right == "000000" {
        "000001"
    } else {
        "000000"
    }
    .to_owned()
}

#[tokio::test]
async fn f10_r03_unknown_and_known_email_get_the_same_answer() {
    let harness = Harness::new().await;
    harness.sign_in("known@example.test").await;
    let users_before = harness.count("SELECT count(*) FROM users").await;

    let known = harness.request_otp("known@example.test").await;
    harness.clock.advance(61);
    let unknown = harness.request_otp("stranger@example.test").await;

    assert_eq!(known.status, 202);
    assert_eq!(unknown.status, 202);
    assert_eq!(keys_of(&known.json()), keys_of(&unknown.json()));
    assert_eq!(known.json()["expires_in"], 600);
    assert_eq!(known.json()["resend_after"], 60);
    assert_eq!(known.json()["expires_in"], unknown.json()["expires_in"]);
    assert_eq!(known.json()["resend_after"], unknown.json()["resend_after"]);
    assert_eq!(known.header("content-type"), unknown.header("content-type"));
    assert_eq!(
        harness.count("SELECT count(*) FROM users").await,
        users_before,
        "asking for a code creates no account"
    );
    assert!(
        harness
            .mailer
            .last_code_for("stranger@example.test")
            .is_some()
    );
}

#[tokio::test]
async fn f10_r03_otp_request_validates_the_body() {
    let harness = Harness::new().await;
    let too_long = format!("{}@example.test", "a".repeat(250));
    for email in ["nonsense", "", "a@b", too_long.as_str()] {
        let reply = harness
            .send(
                post("/api/v1/auth/otp")
                    .fresh_key()
                    .json(&json!({"email": email, "locale": "vi"})),
            )
            .await;
        assert_eq!(reply.status, 422, "{email}");
        assert_eq!(reply.code(), code::VALIDATION_FAILED);
        assert_eq!(reply.json()["errors"][0]["field"], "email");
        assert_eq!(reply.json()["errors"][0]["code"], "INVALID");
        assert_eq!(
            reply.header("content-type").as_deref(),
            Some("application/problem+json")
        );
    }
    let missing = harness
        .send(
            post("/api/v1/auth/otp")
                .fresh_key()
                .json(&json!({"email": "a@b.test"})),
        )
        .await;
    assert_eq!(missing.status, 422);
    assert_eq!(missing.json()["errors"][0]["field"], "locale");
    assert_eq!(missing.json()["errors"][0]["code"], "REQUIRED");

    let hostile = harness
        .send(post("/api/v1/auth/otp").fresh_key().json(
            &json!({"email": "a@b.test", "locale": "en", "roles": ["admin"], "account_type": "staff"}),
        ))
        .await;
    assert_eq!(hostile.status, 422);
    let fields: BTreeSet<String> = hostile.json()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["field"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        fields,
        BTreeSet::from(["roles".to_owned(), "account_type".to_owned()])
    );

    let broken = harness
        .send(post("/api/v1/auth/otp").fresh_key().raw("{"))
        .await;
    assert_eq!(broken.status, 400);
    assert_eq!(broken.code(), code::BAD_REQUEST);

    let huge = format!(
        r#"{{"email":"a@b.test","locale":"en","pad":"{}"}}"#,
        "x".repeat(17 * 1024)
    );
    let large = harness
        .send(post("/api/v1/auth/otp").fresh_key().raw(&huge))
        .await;
    assert_eq!(large.status, 413);
    assert_eq!(harness.count("SELECT count(*) FROM otp_codes").await, 0);
    assert_eq!(harness.mailer.sent().len(), 0);
}

#[tokio::test]
async fn f10_r03_email_is_trimmed_and_lower_cased() {
    let harness = Harness::new().await;
    let reply = harness.request_otp("  Mixed.Case@Example.TEST ").await;
    assert_eq!(reply.status, 202);
    assert!(
        harness
            .mailer
            .last_code_for("mixed.case@example.test")
            .is_some()
    );
    let stored: String = sqlx::query_scalar("SELECT email FROM otp_codes")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(stored, "mixed.case@example.test");
}

#[tokio::test]
async fn f10_r09_five_wrong_tries_cancel_the_code() {
    let harness = Harness::new().await;
    let email = "five@example.test";

    let (id, right) = challenge_for(&harness, email).await;
    let wrong = wrong_code(&right);
    for _ in 0..4 {
        let reply = harness.verify(&id, &wrong).await;
        assert_eq!(reply.status, 422);
        assert_eq!(reply.code(), code::OTP_INVALID);
    }
    let fine = harness.verify(&id, &right).await;
    assert_eq!(fine.status, 200, "4 wrong then the right code still works");

    harness.clock.advance(61);
    let (id, right) = challenge_for(&harness, "five-b@example.test").await;
    let wrong = wrong_code(&right);
    for _ in 0..4 {
        assert_eq!(harness.verify(&id, &wrong).await.status, 422);
    }
    let fifth = harness.verify(&id, &wrong).await;
    assert_eq!(fifth.status, 429);
    assert_eq!(fifth.code(), code::OTP_LOCKED);
    assert!(fifth.header("retry-after").is_some());
    let after = harness.verify(&id, &right).await;
    assert_eq!(after.status, 429, "even the right code is refused");
    assert_eq!(after.code(), code::OTP_LOCKED);
    assert!(after.cookie("ielts_at").is_none());
    assert_eq!(
        harness
            .count("SELECT count(*) FROM users WHERE email = 'five-b@example.test'")
            .await,
        0
    );
}

#[tokio::test]
async fn f10_r09_unknown_challenge_and_bad_codes() {
    let harness = Harness::new().await;
    let unknown = harness.verify(&Uuid::now_v7().to_string(), "123456").await;
    assert_eq!(unknown.status, 422);
    assert_eq!(unknown.code(), code::OTP_INVALID);

    let (id, _) = challenge_for(&harness, "bad@example.test").await;
    for bad in ["12345", "1234567", "12345a", ""] {
        let reply = harness.verify(&id, bad).await;
        assert_eq!(reply.status, 422, "{bad}");
        assert_eq!(reply.code(), code::VALIDATION_FAILED);
    }
    let attempts: i32 = sqlx::query_scalar("SELECT attempts FROM otp_codes")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(
        attempts, 0,
        "a code that is not even six digits is not a try"
    );

    let hostile = harness
        .send(post("/api/v1/auth/otp/verify").fresh_key().json(&json!({
            "challenge_id": id,
            "code": "123456",
            "device": Harness::device_json("x"),
            "roles": ["admin"],
        })))
        .await;
    assert_eq!(hostile.status, 422);
    assert_eq!(hostile.json()["errors"][0]["code"], "UNKNOWN_FIELD");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f10_r09_parallel_wrong_guesses_never_exceed_five() {
    let harness = Harness::new().await;
    let (id, right) = challenge_for(&harness, "race@example.test").await;
    let wrong = wrong_code(&right);
    let replies = join_all((0..30).map(|_| harness.verify(&id, &wrong))).await;
    let invalid = replies.iter().filter(|reply| reply.status == 422).count();
    let locked = replies.iter().filter(|reply| reply.status == 429).count();
    assert_eq!(
        invalid, 4,
        "only four wrong tries are counted as plain wrong"
    );
    assert_eq!(
        locked, 26,
        "the fifth cancels and every later try is locked out"
    );
    let attempts: i32 = sqlx::query_scalar("SELECT attempts FROM otp_codes")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(attempts, 5);
    assert_eq!(harness.verify(&id, &right).await.status, 429);
}

#[tokio::test]
async fn f10_r09_code_expires_after_ten_minutes() {
    let harness = Harness::new().await;
    let (id, right) = challenge_for(&harness, "late@example.test").await;
    harness.clock.advance(599);
    assert_eq!(
        harness.verify(&id, &right).await.status,
        200,
        "599 s is still fine"
    );

    harness.clock.advance(61);
    let (id, right) = challenge_for(&harness, "later@example.test").await;
    harness.clock.advance(600);
    let expired = harness.verify(&id, &right).await;
    assert_eq!(expired.status, 410);
    assert_eq!(expired.code(), code::OTP_EXPIRED);
    assert_eq!(
        harness
            .count("SELECT count(*) FROM users WHERE email = 'later@example.test'")
            .await,
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f10_r09_code_is_single_use_also_in_parallel() {
    let harness = Harness::new().await;
    // Five tries is all a challenge allows, so five parallel right codes can all be counted
    // before the first one is used up; only the guard on the use may let exactly one win.
    for round in 0..10 {
        let email = format!("twice{round}@example.test");
        let (id, right) = challenge_for(&harness, &email).await;
        let replies = join_all((0..5).map(|_| harness.verify(&id, &right))).await;
        let ok = replies.iter().filter(|reply| reply.status == 200).count();
        let refused: Vec<_> = replies.iter().filter(|reply| reply.status == 422).collect();
        assert_eq!(ok, 1, "round {round}");
        assert_eq!(refused.len(), 4, "round {round}");
        assert!(
            refused
                .iter()
                .all(|reply| reply.code() == code::OTP_INVALID)
        );
        assert_eq!(
            harness.count("SELECT count(*) FROM sessions").await,
            round + 1,
            "one session per code"
        );
        let again = harness.verify(&id, &right).await;
        assert_eq!(again.status, 422, "a used code is never accepted again");
    }
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 10);
    assert_eq!(harness.count("SELECT count(*) FROM devices").await, 10);
}

#[tokio::test]
async fn f10_r09_send_limits() {
    let harness = Harness::new().await;
    let email = "limit@example.test";
    assert_eq!(harness.request_otp(email).await.status, 202);

    let soon = harness.request_otp(email).await;
    assert_eq!(soon.status, 429);
    assert_eq!(soon.code(), code::OTP_RATE_LIMITED);
    assert_eq!(soon.header("retry-after").as_deref(), Some("60"));
    assert_eq!(harness.request_otp("other@example.test").await.status, 202);

    harness.clock.advance(59);
    let nearly = harness.request_otp(email).await;
    assert_eq!(nearly.status, 429);
    assert_eq!(nearly.header("retry-after").as_deref(), Some("1"));

    harness.clock.advance(1);
    assert_eq!(
        harness.request_otp(email).await.status,
        202,
        "60 s later it is allowed"
    );
    for _ in 0..3 {
        harness.clock.advance(60);
        assert_eq!(harness.request_otp(email).await.status, 202);
    }
    // Five codes are now in the last hour (at 0, 60, 120, 180, 240 seconds).
    harness.clock.advance(60);
    let sixth = harness.request_otp(email).await;
    assert_eq!(sixth.status, 429);
    assert_eq!(sixth.code(), code::OTP_RATE_LIMITED);
    assert_eq!(sixth.header("retry-after").as_deref(), Some("3300"));
    assert_eq!(
        harness.request_otp("fresh@example.test").await.status,
        202,
        "other emails are free"
    );

    harness.clock.advance(3299);
    let nearly = harness.request_otp(email).await;
    assert_eq!(nearly.status, 429);
    assert_eq!(nearly.header("retry-after").as_deref(), Some("1"));
    harness.clock.advance(1);
    assert_eq!(
        harness.request_otp(email).await.status,
        202,
        "the oldest code left the hour"
    );
}

#[tokio::test]
async fn f10_r09_stored_code_is_not_the_code() {
    let harness = Harness::with_random(Arc::new(ZeroRandom)).await;
    let (first, code_a) = challenge_for(&harness, "same@example.test").await;
    harness.clock.advance(61);
    let (second, code_b) = challenge_for(&harness, "same@example.test").await;
    assert_eq!(code_a, "000000");
    assert_eq!(
        code_a, code_b,
        "the random source gives the same code twice"
    );

    let rows: Vec<String> = sqlx::query_scalar("SELECT row_to_json(o)::text FROM otp_codes o")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert!(!row.contains("000000"), "{row}");
    }
    let hashes: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT code_hmac FROM otp_codes WHERE challenge_id = ANY($1)")
            .bind(vec![
                Uuid::parse_str(&first).unwrap(),
                Uuid::parse_str(&second).unwrap(),
            ])
            .fetch_all(&harness.pool)
            .await
            .unwrap();
    assert_eq!(hashes.len(), 2);
    assert_ne!(
        hashes[0], hashes[1],
        "the same code hashes differently per challenge"
    );
    assert!(hashes.iter().all(|hash| hash.len() == 32));
}

#[tokio::test]
async fn f10_r09_mail_failure_cancels_challenge() {
    let harness = Harness::new().await;
    let email = "down@example.test";
    harness.mailer.set_failing(true);
    for _ in 0..6 {
        let reply = harness.request_otp(email).await;
        assert_eq!(reply.status, 503);
        assert_eq!(reply.code(), code::MAIL_UNAVAILABLE);
    }
    assert_eq!(
        harness
            .count("SELECT count(*) FROM otp_codes WHERE canceled_at IS NOT NULL AND mail_failed_at IS NOT NULL")
            .await,
        6
    );
    harness.mailer.set_failing(false);
    let ok = harness.request_otp(email).await;
    assert_eq!(
        ok.status, 202,
        "failed sends do not count against the limits"
    );
    assert_eq!(harness.mailer.sent().len(), 1);

    let id = ok.json()["challenge_id"].as_str().unwrap().to_owned();
    let failed_id: Uuid = sqlx::query_scalar(
        "SELECT challenge_id FROM otp_codes WHERE mail_failed_at IS NOT NULL LIMIT 1",
    )
    .fetch_one(&harness.pool)
    .await
    .unwrap();
    let reply = harness.verify(&failed_id.to_string(), "123456").await;
    assert_eq!(reply.status, 422, "a canceled challenge cannot be used");
    assert_ne!(id, failed_id.to_string());
}

#[tokio::test]
async fn f10_r03_idempotent_otp_request_replays() {
    let harness = Harness::new().await;
    let key = Uuid::now_v7();
    let body = json!({"email": "idem@example.test", "locale": "en"});
    let first = harness
        .send(post("/api/v1/auth/otp").key(key).json(&body))
        .await;
    assert_eq!(first.status, 202);
    assert_eq!(first.header("idempotent-replayed"), None);
    let second = harness
        .send(post("/api/v1/auth/otp").key(key).json(&body))
        .await;
    assert_eq!(second.status, 202);
    assert_eq!(
        second.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(first.json(), second.json());
    assert_eq!(harness.mailer.sent().len(), 1, "one mail");
    assert_eq!(
        harness.count("SELECT count(*) FROM otp_codes").await,
        1,
        "one challenge"
    );

    let other = harness
        .send(
            post("/api/v1/auth/otp")
                .key(key)
                .json(&json!({"email": "other@example.test", "locale": "en"})),
        )
        .await;
    assert_eq!(other.status, 409);
    assert_eq!(other.code(), code::IDEMPOTENCY_MISMATCH);

    let missing = harness.send(post("/api/v1/auth/otp").json(&body)).await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.code(), code::IDEMPOTENCY_KEY_REQUIRED);
    let not_uuid = harness
        .send(
            post("/api/v1/auth/otp")
                .header("Idempotency-Key", "abc")
                .json(&body),
        )
        .await;
    assert_eq!(not_uuid.status, 400);
    assert_eq!(not_uuid.code(), code::IDEMPOTENCY_KEY_REQUIRED);
}

#[tokio::test]
async fn f10_r03_a_failed_request_does_not_burn_its_key() {
    let harness = Harness::new().await;
    let key = Uuid::now_v7();
    harness.mailer.set_failing(true);
    let body = json!({"email": "retry@example.test", "locale": "en"});
    assert_eq!(
        harness
            .send(post("/api/v1/auth/otp").key(key).json(&body))
            .await
            .status,
        503
    );
    harness.mailer.set_failing(false);
    let again = harness
        .send(post("/api/v1/auth/otp").key(key).json(&body))
        .await;
    assert_eq!(
        again.status, 202,
        "the same key can be used again after a failure"
    );
    assert_eq!(again.header("idempotent-replayed"), None);
}

#[tokio::test]
async fn f10_r03_idempotency_in_progress_and_takeover() {
    let harness = Harness::new().await;
    let key = Uuid::now_v7();
    let body = json!({"email": "slow@example.test", "locale": "en"});
    let raw = body.to_string();
    sqlx::query(
        "INSERT INTO idempotency_keys (scope, method, path, key, request_hash, state, created_at) \
         VALUES ($1, 'POST', '/api/v1/auth/otp', $2, $3, 'in_progress', $4)",
    )
    .bind(Uuid::nil())
    .bind(key)
    .bind(Sha256::digest(raw.as_bytes()).to_vec())
    .bind(harness.now())
    .execute(&harness.pool)
    .await
    .unwrap();

    let busy = harness
        .send(post("/api/v1/auth/otp").key(key).raw(&raw))
        .await;
    assert_eq!(busy.status, 409);
    assert_eq!(busy.code(), code::IDEMPOTENCY_IN_PROGRESS);

    harness.clock.advance(59);
    assert_eq!(
        harness
            .send(post("/api/v1/auth/otp").key(key).raw(&raw))
            .await
            .status,
        409
    );
    harness.clock.advance(1);
    let taken = harness
        .send(post("/api/v1/auth/otp").key(key).raw(&raw))
        .await;
    assert_eq!(
        taken.status, 202,
        "a first call older than 60 s is taken over"
    );
    assert_eq!(harness.mailer.sent().len(), 1);
}

#[tokio::test]
async fn f10_r03_no_row_leaks_through_sign_in_responses() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("shape@example.test").await;
    let text = signed.body.to_string();
    assert!(!text.contains(&signed.access));
    assert!(!text.contains(&signed.refresh));
    assert!(!text.contains("token"));
    let keys = keys_of(&signed.body);
    assert_eq!(
        keys,
        BTreeSet::from([
            "session_id".to_owned(),
            "device_id".to_owned(),
            "access_expires_at".to_owned(),
            "user".to_owned(),
        ])
    );
    let user_keys = keys_of(&signed.body["user"]);
    assert_eq!(
        user_keys,
        [
            "id",
            "email",
            "display_name",
            "roles",
            "groups",
            "tz",
            "locale"
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    );
}
