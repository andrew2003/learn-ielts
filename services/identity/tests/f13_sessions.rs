#![cfg(test)]

mod support;

use std::collections::BTreeSet;

use common::auth::{InternalClaims, InternalKey, VerifyError};
use common::problem::code;
use futures_util::future::join_all;
use serde_json::{Value, json};
use support::{Harness, SignedIn, delete, get, patch, post};
use time::Duration;
use uuid::Uuid;

fn text_set(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn f10_r03_verify_creates_account_session_and_event() {
    let harness = Harness::new().await;
    let email = "new.person@example.test";
    let asked = harness.request_otp(email).await;
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    let mail_code = harness.mailer.last_code_for(email).unwrap();
    let reply = harness.verify(&challenge, &mail_code).await;

    assert_eq!(reply.status, 200, "{}", reply.text());
    let cookies = reply.set_cookies();
    assert_eq!(cookies.len(), 2);
    let access = cookies
        .iter()
        .find(|line| line.starts_with("ielts_at="))
        .unwrap();
    let refresh = cookies
        .iter()
        .find(|line| line.starts_with("ielts_rt="))
        .unwrap();
    for line in [access, refresh] {
        assert!(line.contains("HttpOnly"), "{line}");
        assert!(line.contains("Secure"), "{line}");
        assert!(line.contains("SameSite=Lax"), "{line}");
    }
    assert!(
        access.contains("Path=/;") && access.contains("Max-Age=600"),
        "{access}"
    );
    assert!(
        refresh.contains("Path=/api/v1/auth;") && refresh.contains("Max-Age=2592000"),
        "{refresh}"
    );
    let body = reply.json();
    let text = body.to_string();
    let access_value = reply.cookie("ielts_at").unwrap();
    let refresh_value = reply.cookie("ielts_rt").unwrap();
    assert!(!text.contains(&access_value) && !text.contains(&refresh_value));
    assert_eq!(body["user"]["email"], email);
    assert_eq!(body["user"]["roles"], json!(["learner"]));
    assert_eq!(body["user"]["groups"], json!([]));
    assert_eq!(body["user"]["display_name"], Value::Null);
    assert_eq!(body["user"]["tz"], "Asia/Ho_Chi_Minh");
    assert_eq!(
        body["user"]["locale"], "en",
        "the account takes the language of the request"
    );

    let claims = harness
        .verifier()
        .verify(&access_value, harness.now())
        .unwrap();
    assert_eq!(claims.sub.to_string(), body["user"]["id"].as_str().unwrap());
    assert_eq!(claims.sid.to_string(), body["session_id"].as_str().unwrap());
    assert_eq!(claims.did.to_string(), body["device_id"].as_str().unwrap());
    assert_eq!(claims.exp - claims.iat, 600);
    assert_eq!(claims.iss, "learn-ielts-identity");

    let created = harness.events_named("identity.user.created.v1").await;
    assert_eq!(created.len(), 1);
    assert_eq!(created[0]["user_id"], body["user"]["id"]);
    assert_eq!(created[0]["locale"], "en");
    assert_eq!(created[0]["tz"], "Asia/Ho_Chi_Minh");
    assert!(
        !created[0].to_string().contains(email),
        "events carry no email"
    );

    harness.clock.advance(61);
    harness.sign_in_device(email, "Second device").await;
    assert_eq!(
        harness.events_named("identity.user.created.v1").await.len(),
        1,
        "the next sign-in is not a new account"
    );
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 1);
    assert_eq!(harness.count("SELECT count(*) FROM devices").await, 2);
    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT current_token_hash FROM sessions")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    assert!(
        stored.iter().all(|hash| hash.len() == 32),
        "only hashes of refresh values are stored"
    );
    assert!(
        !stored.iter().any(|hash| hash == refresh_value.as_bytes()),
        "the refresh value itself is not stored"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f10_r03_verify_two_parallel_new_emails_one_account() {
    let harness = Harness::new().await;
    let email = "double@example.test";
    let first = harness.request_otp(email).await;
    let first_id = first.json()["challenge_id"].as_str().unwrap().to_owned();
    let first_code = harness.mailer.last_code_for(email).unwrap();
    harness.clock.advance(61);
    let second = harness.request_otp(email).await;
    let second_id = second.json()["challenge_id"].as_str().unwrap().to_owned();
    let second_code = harness.mailer.last_code_for(email).unwrap();

    let replies = join_all([
        harness.verify_as(&first_id, &first_code, "Phone"),
        harness.verify_as(&second_id, &second_code, "Laptop"),
    ])
    .await;
    assert!(
        replies.iter().all(|reply| reply.status == 200),
        "{:?}",
        replies.iter().map(|r| r.text()).collect::<Vec<_>>()
    );
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 1);
    assert_eq!(harness.count("SELECT count(*) FROM user_roles").await, 1);
    assert_eq!(harness.count("SELECT count(*) FROM sessions").await, 2);
    assert_eq!(
        harness.events_named("identity.user.created.v1").await.len(),
        1
    );
    assert_eq!(
        replies[0].json()["user"]["id"],
        replies[1].json()["user"]["id"]
    );
}

#[tokio::test]
async fn f10_r03_locked_user_cannot_sign_in() {
    let harness = Harness::new().await;
    let email = "locked@example.test";
    harness.sign_in(email).await;
    sqlx::query("UPDATE users SET status = 'locked'")
        .execute(&harness.pool)
        .await
        .unwrap();
    let asked = harness.request_otp(email).await;
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    let mail_code = harness.mailer.last_code_for(email).unwrap();
    let refused = harness.verify(&challenge, &mail_code).await;
    assert_eq!(refused.status, 422);
    assert_eq!(refused.code(), code::OTP_INVALID);
    assert!(refused.cookie("ielts_at").is_none());
    assert_eq!(
        harness
            .count("SELECT count(*) FROM otp_codes WHERE consumed_at IS NOT NULL")
            .await,
        1,
        "only the first sign-in consumed a code"
    );
    sqlx::query("UPDATE users SET status = 'active'")
        .execute(&harness.pool)
        .await
        .unwrap();
    assert_eq!(harness.verify(&challenge, &mail_code).await.status, 200);
}

#[tokio::test]
async fn f10_r03_idempotent_verify_replay_has_no_cookies() {
    let harness = Harness::new().await;
    let email = "replay@example.test";
    let asked = harness.request_otp(email).await;
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    let mail_code = harness.mailer.last_code_for(email).unwrap();
    let key = Uuid::now_v7();
    let body = json!({"challenge_id": challenge, "code": mail_code, "device": Harness::device_json("Phone")});
    let first = harness
        .send(post("/api/v1/auth/otp/verify").key(key).json(&body))
        .await;
    let second = harness
        .send(post("/api/v1/auth/otp/verify").key(key).json(&body))
        .await;
    assert_eq!(first.status, 200);
    assert_eq!(first.set_cookies().len(), 2);
    assert_eq!(second.status, 200);
    assert!(
        second.set_cookies().is_empty(),
        "a replay never carries Set-Cookie"
    );
    assert_eq!(
        second.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(first.json(), second.json());
    assert_eq!(harness.count("SELECT count(*) FROM sessions").await, 1);
}

#[tokio::test]
async fn f13_r05_refresh_rotates_and_old_token_dies() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("rotate@example.test").await;
    let first = harness.refresh_with(&signed.refresh).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let new_refresh = first.cookie("ielts_rt").unwrap();
    assert_ne!(new_refresh, signed.refresh);
    assert!(first.cookie("ielts_at").is_some());
    assert_eq!(first.json()["session_id"], signed.body["session_id"]);
    assert_eq!(first.json()["device_id"], signed.body["device_id"]);
    assert!(!first.text().contains(&new_refresh));
    let line = first
        .set_cookies()
        .into_iter()
        .find(|l| l.starts_with("ielts_rt="))
        .unwrap();
    assert!(line.contains("HttpOnly; Secure; SameSite=Lax"), "{line}");

    harness.clock.advance(11);
    let second = harness.refresh_with(&new_refresh).await;
    assert_eq!(second.status, 200, "the new value keeps working");
    let newest = second.cookie("ielts_rt").unwrap();

    harness.clock.advance(11);
    let reused = harness.refresh_with(&signed.refresh).await;
    assert_eq!(reused.status, 401);
    assert_eq!(reused.code(), code::REFRESH_REUSED);
    let cleared = reused.set_cookies();
    assert_eq!(cleared.len(), 2);
    assert!(
        cleared.iter().all(|line| line.contains("Max-Age=0")),
        "{cleared:?}"
    );

    let events = harness.events_named("identity.session.revoked.v1").await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["session_id"], signed.body["session_id"]);
    assert_eq!(events[0]["device_id"], signed.body["device_id"]);
    assert_eq!(events[0]["user_id"], signed.body["user"]["id"]);
    let revoked_reason: String = sqlx::query_scalar("SELECT revoked_reason FROM sessions")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(revoked_reason, "refresh_reused");

    let dead = harness.refresh_with(&newest).await;
    assert_eq!(
        dead.status, 401,
        "the whole session is revoked, also the newest value"
    );
    assert_eq!(dead.code(), code::SESSION_REVOKED);
    assert_eq!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn f13_r05_an_old_value_from_two_rotations_back_is_theft_even_inside_ten_seconds() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("old@example.test").await;
    let one = harness
        .refresh_with(&signed.refresh)
        .await
        .cookie("ielts_rt")
        .unwrap();
    let two = harness.refresh_with(&one).await;
    assert_eq!(two.status, 200);
    let stolen = harness.refresh_with(&signed.refresh).await;
    assert_eq!(stolen.status, 401);
    assert_eq!(stolen.code(), code::REFRESH_REUSED);
}

#[tokio::test]
async fn f13_r05_two_tabs_within_ten_seconds() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("tabs@example.test").await;
    let first = harness.refresh_with(&signed.refresh).await;
    assert_eq!(first.status, 200);
    let newest = first.cookie("ielts_rt").unwrap();

    harness.clock.advance(10);
    let second_tab = harness.refresh_with(&signed.refresh).await;
    assert_eq!(
        second_tab.status, 200,
        "ten seconds later the old value still answers"
    );
    assert!(second_tab.cookie("ielts_at").is_some());
    assert!(
        second_tab.cookie("ielts_rt").is_none(),
        "no second refresh value is issued"
    );
    assert_eq!(second_tab.json()["session_id"], first.json()["session_id"]);

    let live: Option<Uuid> = sqlx::query_scalar("SELECT id FROM sessions WHERE revoked_at IS NULL")
        .fetch_optional(&harness.pool)
        .await
        .unwrap();
    assert!(live.is_some(), "the session is still live");
    assert_eq!(
        harness.refresh_with(&newest).await.status,
        200,
        "the newest value still works"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f13_r05_two_parallel_refreshes_with_the_same_value() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("parallel@example.test").await;
    let replies = join_all((0..2).map(|_| harness.refresh_with(&signed.refresh))).await;
    assert!(replies.iter().all(|reply| reply.status == 200));
    let with_new_value = replies
        .iter()
        .filter(|r| r.cookie("ielts_rt").is_some())
        .count();
    assert_eq!(with_new_value, 1, "exactly one of the two rotates");
    assert_eq!(
        harness
            .count("SELECT count(*) FROM sessions WHERE revoked_at IS NULL")
            .await,
        1
    );
}

#[tokio::test]
async fn f13_r05_refresh_after_expiry_or_revocation() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("expiry@example.test").await;

    let none = harness.send(post("/api/v1/auth/refresh")).await;
    assert_eq!(none.status, 401);
    assert_eq!(none.code(), code::UNAUTHENTICATED);
    let unknown = harness.refresh_with("not-a-real-value").await;
    assert_eq!(unknown.status, 401);
    assert_eq!(unknown.code(), code::UNAUTHENTICATED);
    assert!(
        unknown
            .set_cookies()
            .iter()
            .all(|line| line.contains("Max-Age=0"))
    );

    harness.clock.advance(30 * 24 * 3600 + 1);
    let expired = harness.refresh_with(&signed.refresh).await;
    assert_eq!(expired.status, 401);
    assert_eq!(expired.code(), code::SESSION_EXPIRED);
    assert_eq!(expired.set_cookies().len(), 2);

    let second = harness.sign_in_device("expiry@example.test", "Other").await;
    let logout = harness
        .send(harness.as_user(post("/api/v1/auth/logout").fresh_key(), second.caller))
        .await;
    assert_eq!(logout.status, 204);
    let revoked = harness.refresh_with(&second.refresh).await;
    assert_eq!(revoked.status, 401);
    assert_eq!(revoked.code(), code::SESSION_REVOKED);
}

#[tokio::test]
async fn f13_r05_a_session_never_lives_past_ninety_days() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("ninety@example.test").await;
    let created: time::OffsetDateTime = sqlx::query_scalar("SELECT created_at FROM sessions")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    let mut refresh = signed.refresh.clone();
    for _ in 0..3 {
        harness.clock.advance(29 * 24 * 3600);
        let reply = harness.refresh_with(&refresh).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        refresh = reply.cookie("ielts_rt").unwrap();
    }
    let expires: time::OffsetDateTime = sqlx::query_scalar("SELECT expires_at FROM sessions")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(expires, created + Duration::days(90));
    harness.clock.advance(4 * 24 * 3600);
    let late = harness.refresh_with(&refresh).await;
    assert_eq!(late.status, 401);
    assert_eq!(late.code(), code::SESSION_EXPIRED);
}

#[tokio::test]
async fn f13_r06_remote_logout_of_b_leaves_a() {
    let harness = Harness::new().await;
    let email = "two.devices@example.test";
    let a = harness.sign_in_device(email, "Laptop").await;
    let b = harness.sign_in_device(email, "Phone").await;
    assert_eq!(a.caller.user_id, b.caller.user_id);

    let removed = harness
        .send(harness.as_user(
            delete(&format!("/api/v1/me/devices/{}", b.caller.device_id)).fresh_key(),
            a.caller,
        ))
        .await;
    assert_eq!(removed.status, 204);
    assert_eq!(harness.refresh_with(&b.refresh).await.status, 401);
    assert_eq!(harness.refresh_with(&a.refresh).await.status, 200);

    let list = harness
        .send(harness.as_user(get("/api/v1/me/devices"), a.caller))
        .await;
    assert_eq!(list.status, 200);
    assert_eq!(ids(&list.json()), [a.caller.device_id.to_string()]);

    let events = harness.events_named("identity.session.revoked.v1").await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["device_id"], b.caller.device_id.to_string());
    let reason: String =
        sqlx::query_scalar("SELECT revoked_reason FROM sessions WHERE device_id = $1")
            .bind(b.caller.device_id)
            .fetch_one(&harness.pool)
            .await
            .unwrap();
    assert_eq!(reason, "remote_logout");

    let again = harness
        .send(harness.as_user(
            delete(&format!("/api/v1/me/devices/{}", b.caller.device_id)).fresh_key(),
            a.caller,
        ))
        .await;
    assert_eq!(
        again.status, 404,
        "a device that is already out looks like none"
    );
}

#[tokio::test]
async fn f13_r06_user_a_cannot_touch_user_b_device() {
    let harness = Harness::new().await;
    let a = harness.sign_in("user.a@example.test").await;
    let b = harness.sign_in("user.b@example.test").await;

    let attack = harness
        .send(harness.as_user(
            delete(&format!("/api/v1/me/devices/{}", b.caller.device_id)).fresh_key(),
            a.caller,
        ))
        .await;
    let unknown = harness
        .send(harness.as_user(
            delete(&format!("/api/v1/me/devices/{}", Uuid::now_v7())).fresh_key(),
            a.caller,
        ))
        .await;
    assert_eq!(attack.status, 404);
    assert_eq!(unknown.status, 404);
    assert_eq!(attack.code(), code::NOT_FOUND);
    assert_eq!(
        text_set(&attack.json()),
        text_set(&unknown.json()),
        "the two answers cannot be told apart"
    );
    assert_eq!(attack.json()["title"], unknown.json()["title"]);
    assert_eq!(
        harness.refresh_with(&b.refresh).await.status,
        200,
        "B's device is untouched"
    );

    let list = harness
        .send(harness.as_user(get("/api/v1/me/devices"), a.caller))
        .await;
    assert_eq!(ids(&list.json()), [a.caller.device_id.to_string()]);
    assert!(!list.text().contains(&b.caller.device_id.to_string()));

    let bad = harness
        .send(harness.as_user(
            delete("/api/v1/me/devices/not-a-uuid").fresh_key(),
            a.caller,
        ))
        .await;
    assert_eq!(bad.status, 400);
}

#[tokio::test]
async fn f13_r06_devices_paging_and_current_flag() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("pages@example.test").await;
    let user = signed.caller.user_id;
    let base = harness.now();
    let mut seeded = Vec::new();
    for index in 0..44 {
        // Four devices share each timestamp, so the id decides their order.
        let at = base - Duration::seconds(1 + index / 4);
        seeded.push(
            harness
                .seed_device(user, &format!("Device {index}"), at)
                .await,
        );
    }
    let current = seeded[25];
    let revoked = harness.seed_device(user, "Revoked", base).await;
    sqlx::query("UPDATE sessions SET revoked_at = $2, revoked_reason = 'logout' WHERE id = $1")
        .bind(revoked.session_id)
        .bind(base)
        .execute(&harness.pool)
        .await
        .unwrap();
    let expired = harness.seed_device(user, "Expired", base).await;
    sqlx::query("UPDATE sessions SET expires_at = $2 WHERE id = $1")
        .bind(expired.session_id)
        .bind(base - Duration::seconds(1))
        .execute(&harness.pool)
        .await
        .unwrap();
    let stranger = harness.sign_in("pages.other@example.test").await;

    let mut seen: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut sizes = Vec::new();
    let mut current_flags = 0;
    loop {
        let path = match &cursor {
            None => "/api/v1/me/devices?limit=20".to_owned(),
            Some(value) => format!("/api/v1/me/devices?limit=20&cursor={value}"),
        };
        let reply = harness.send(harness.as_user(get(&path), current)).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        let page = reply.json();
        assert_eq!(
            text_set(&page),
            BTreeSet::from([
                "items".to_owned(),
                "next_cursor".to_owned(),
                "has_more".to_owned()
            ])
        );
        sizes.push(page["items"].as_array().unwrap().len());
        for item in page["items"].as_array().unwrap() {
            if item["current"] == true {
                current_flags += 1;
                assert_eq!(item["id"], current.device_id.to_string());
            }
        }
        seen.extend(ids(&page));
        if page["has_more"] == true {
            cursor = Some(page["next_cursor"].as_str().unwrap().to_owned());
        } else {
            assert_eq!(page["next_cursor"], Value::Null);
            break;
        }
    }
    assert_eq!(sizes, [20, 20, 5]);
    assert_eq!(current_flags, 1);
    let unique: BTreeSet<_> = seen.iter().collect();
    assert_eq!(unique.len(), 45, "no duplicates");
    assert!(!seen.contains(&revoked.device_id.to_string()));
    assert!(!seen.contains(&expired.device_id.to_string()));
    assert!(!seen.contains(&stranger.caller.device_id.to_string()));
    assert_eq!(
        seen.last().map(String::as_str),
        Some(signed.caller.device_id.to_string().as_str()),
        "the device that signed in first was used least recently"
    );

    let mut expected = seen.clone();
    let rows: Vec<(Uuid, time::OffsetDateTime)> = sqlx::query_as(
        "SELECT d.id, d.last_used_at FROM devices d JOIN sessions s ON s.device_id = d.id \
         WHERE d.user_id = $1 AND s.revoked_at IS NULL AND s.expires_at > $2",
    )
    .bind(user)
    .bind(harness.now())
    .fetch_all(&harness.pool)
    .await
    .unwrap();
    let mut rows = rows;
    rows.sort_by(|left, right| right.1.cmp(&left.1).then(right.0.cmp(&left.0)));
    expected.clear();
    expected.extend(rows.iter().map(|row| row.0.to_string()));
    assert_eq!(
        seen, expected,
        "ordered by last use, then id, both newest first"
    );

    for query in [
        "cursor=tampered",
        "cursor=",
        "limit=0",
        "limit=101",
        "limit=abc",
    ] {
        let reply = harness
            .send(harness.as_user(get(&format!("/api/v1/me/devices?{query}")), current))
            .await;
        assert_eq!(reply.status, 422, "{query}");
        assert_eq!(reply.code(), code::VALIDATION_FAILED);
    }
    let default_page = harness
        .send(harness.as_user(get("/api/v1/me/devices"), current))
        .await;
    assert_eq!(default_page.json()["items"].as_array().unwrap().len(), 20);
    let big = harness
        .send(harness.as_user(get("/api/v1/me/devices?limit=100"), current))
        .await;
    assert_eq!(big.json()["items"].as_array().unwrap().len(), 45);
    assert_eq!(big.json()["has_more"], false);
}

#[tokio::test]
async fn f13_r06_logout_twice() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("logout@example.test").await;
    let key = Uuid::now_v7();
    let first = harness
        .send(harness.as_user(post("/api/v1/auth/logout").key(key), signed.caller))
        .await;
    assert_eq!(first.status, 204);
    assert!(first.bytes.is_empty());
    let cookies = first.set_cookies();
    assert_eq!(cookies.len(), 2);
    assert!(
        cookies
            .iter()
            .any(|l| l.starts_with("ielts_at=;") && l.contains("Max-Age=0")),
        "{cookies:?}"
    );
    assert!(
        cookies.iter().any(|l| l.starts_with("ielts_rt=;")
            && l.contains("Path=/api/v1/auth")
            && l.contains("Max-Age=0")),
        "{cookies:?}"
    );

    let second = harness
        .send(harness.as_user(post("/api/v1/auth/logout").fresh_key(), signed.caller))
        .await;
    assert_eq!(second.status, 204);
    assert_eq!(second.set_cookies().len(), 2);
    let replay = harness
        .send(harness.as_user(post("/api/v1/auth/logout").key(key), signed.caller))
        .await;
    assert_eq!(replay.status, 204);
    assert!(replay.set_cookies().is_empty());
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .len(),
        1,
        "one event"
    );
    let reason: String = sqlx::query_scalar("SELECT revoked_reason FROM sessions")
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(reason, "logout");
}

#[tokio::test]
async fn f10_r03_internal_auth_required_and_service_only() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("auth@example.test").await;

    assert_eq!(harness.send(get("/api/v1/me")).await.status, 401);
    let garbage = harness
        .send(get("/api/v1/me").header("X-Internal-Auth", "garbage"))
        .await;
    assert_eq!(garbage.status, 401);
    assert_eq!(garbage.code(), code::UNAUTHENTICATED);

    let expired = harness.internal_token(Some(signed.caller));
    harness.clock.advance(61);
    let stale = harness
        .send(get("/api/v1/me").header("X-Internal-Auth", &expired))
        .await;
    assert_eq!(stale.status, 401);

    let other_key = InternalKey::from_base64(&base64_of(&[9u8; 32])).unwrap();
    let claims = InternalClaims::for_service("gateway", "t", harness.now()).with_user(
        signed.caller.user_id,
        signed.caller.session_id,
        signed.caller.device_id,
        vec![],
        vec![],
    );
    let forged = other_key.sign(&claims).unwrap();
    assert_eq!(
        harness
            .send(get("/api/v1/me").header("X-Internal-Auth", &forged))
            .await
            .status,
        401
    );

    let service_on_user_route = harness.send(harness.as_service(get("/api/v1/me"))).await;
    assert_eq!(
        service_on_user_route.status, 401,
        "a token without a user cannot read /me"
    );

    let user_on_internal = harness
        .send(harness.as_user(get("/internal/v1/jwks"), signed.caller))
        .await;
    assert_eq!(
        user_on_internal.status, 401,
        "an internal route needs a service-only token"
    );
    let user_on_revoked = harness
        .send(harness.as_user(get("/internal/v1/sessions/revoked"), signed.caller))
        .await;
    assert_eq!(user_on_revoked.status, 401);
    assert_eq!(harness.send(get("/internal/v1/jwks")).await.status, 401);

    let jwks = harness
        .send(harness.as_service(get("/internal/v1/jwks")))
        .await;
    assert_eq!(jwks.status, 200);
    let key = &jwks.json()["keys"][0];
    assert_eq!(key["kty"], "OKP");
    assert_eq!(key["alg"], "EdDSA");
    assert!(key["x"].as_str().is_some_and(|x| !x.is_empty()));
    assert!(key.get("d").is_none(), "the private key is never published");
    let published: common::auth::Jwks = serde_json::from_value(jwks.json()).unwrap();
    let verifier = common::auth::AccessTokenVerifier::from_jwks(&published);
    assert!(
        verifier.verify(&signed.access, harness.now()).is_ok(),
        "a gateway can verify with what it fetched"
    );
    assert_eq!(
        verifier.verify("a.b.c", harness.now()),
        Err(VerifyError::Malformed)
    );
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[tokio::test]
async fn f10_r03_caller_identity_comes_only_from_the_token() {
    let harness = Harness::new().await;
    let a = harness.sign_in("caller.a@example.test").await;
    let b = harness.sign_in("caller.b@example.test").await;

    let body = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .json(&json!({"user_id": b.caller.user_id, "display_name": "X"})),
                a.caller,
            ),
        )
        .await;
    assert_eq!(body.status, 422);
    assert_eq!(body.json()["errors"][0]["field"], "user_id");
    assert_eq!(body.json()["errors"][0]["code"], "UNKNOWN_FIELD");

    let query = harness
        .send(harness.as_user(
            get(&format!("/api/v1/me?user_id={}", b.caller.user_id)),
            a.caller,
        ))
        .await;
    assert_eq!(query.status, 200);
    assert_eq!(
        query.json()["email"],
        "caller.a@example.test",
        "the query is ignored"
    );

    let header = harness
        .send(
            harness
                .as_user(get("/api/v1/me"), a.caller)
                .header("X-User-Id", &b.caller.user_id.to_string()),
        )
        .await;
    assert_eq!(
        header.json()["email"],
        "caller.a@example.test",
        "other headers are ignored"
    );
    let name: Option<String> = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(b.caller.user_id)
        .fetch_one(&harness.pool)
        .await
        .unwrap();
    assert_eq!(name, None);
}

#[tokio::test]
async fn f10_r03_patch_me() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("patch@example.test").await;
    let caller = signed.caller;

    let before = harness
        .send(harness.as_user(get("/api/v1/me"), caller))
        .await;
    assert_eq!(before.status, 200);
    assert_eq!(before.header("etag").as_deref(), Some("\"1\""));
    assert_eq!(before.json(), signed.body["user"]);

    let changed = harness
        .send(harness.as_user(
            patch("/api/v1/me").fresh_key().json(&json!({
                "display_name": "  Nguyen Lan ",
                "tz": "Europe/London",
                "locale": "vi",
            })),
            caller,
        ))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_eq!(changed.header("etag").as_deref(), Some("\"2\""));
    assert_eq!(changed.json()["display_name"], "Nguyen Lan");
    assert_eq!(changed.json()["tz"], "Europe/London");
    assert_eq!(changed.json()["locale"], "vi");
    let events = harness.events_named("identity.profile.updated.v1").await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["version"], 2);
    assert_eq!(
        events[0]["changed_fields"],
        json!(["display_name", "tz", "locale"])
    );
    let event_text = events[0].to_string();
    assert!(
        !event_text.contains("Lan") && !event_text.contains("London"),
        "names only, never values"
    );

    let after = harness
        .send(harness.as_user(get("/api/v1/me"), caller))
        .await;
    assert_eq!(after.header("etag").as_deref(), Some("\"2\""));
    assert_eq!(after.json(), changed.json());

    let empty = harness
        .send(harness.as_user(patch("/api/v1/me").fresh_key().json(&json!({})), caller))
        .await;
    assert_eq!(empty.status, 200);
    assert_eq!(empty.header("etag").as_deref(), Some("\"2\""));
    let same = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .json(&json!({"display_name": "Nguyen Lan", "locale": "vi"})),
                caller,
            ),
        )
        .await;
    assert_eq!(
        same.header("etag").as_deref(),
        Some("\"2\""),
        "writing the same values changes nothing"
    );
    assert_eq!(
        harness
            .events_named("identity.profile.updated.v1")
            .await
            .len(),
        1
    );

    let stale = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .header("If-Match", "\"1\"")
                    .json(&json!({"display_name": "Old"})),
                caller,
            ),
        )
        .await;
    assert_eq!(stale.status, 412);
    assert_eq!(stale.code(), code::PRECONDITION_FAILED);
    let fresh = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .header("If-Match", "\"2\"")
                    .json(&json!({"display_name": null})),
                caller,
            ),
        )
        .await;
    assert_eq!(fresh.status, 200);
    assert_eq!(fresh.json()["display_name"], Value::Null);
    assert_eq!(fresh.header("etag").as_deref(), Some("\"3\""));
    let stale_empty = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .header("If-Match", "\"1\"")
                    .json(&json!({})),
                caller,
            ),
        )
        .await;
    assert_eq!(
        stale_empty.status, 412,
        "the version is checked also for an empty change"
    );

    let long = "x".repeat(61);
    for (body, field) in [
        (json!({"tz": "Mars/Base"}), "tz"),
        (json!({"display_name": long}), "display_name"),
        (json!({"display_name": ""}), "display_name"),
        (json!({"display_name": 5}), "display_name"),
        (json!({"locale": "fr"}), "locale"),
        (json!({"tz": 5}), "tz"),
    ] {
        let reply = harness
            .send(harness.as_user(patch("/api/v1/me").fresh_key().json(&body), caller))
            .await;
        assert_eq!(reply.status, 422, "{body}");
        assert_eq!(reply.json()["errors"][0]["field"], field, "{body}");
    }
    for body in [
        json!({"roles": ["admin"]}),
        json!({"email": "x@y.test"}),
        json!({"groups": []}),
    ] {
        let reply = harness
            .send(harness.as_user(patch("/api/v1/me").fresh_key().json(&body), caller))
            .await;
        assert_eq!(reply.status, 422, "{body}");
        assert_eq!(reply.json()["errors"][0]["code"], "UNKNOWN_FIELD");
    }
    let roles: Vec<String> = sqlx::query_scalar("SELECT role FROM user_roles")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    assert_eq!(roles, ["learner"]);
    assert_eq!(
        harness
            .events_named("identity.profile.updated.v1")
            .await
            .len(),
        2
    );
}

#[tokio::test]
async fn f10_r03_idempotency_scope_is_per_user() {
    let harness = Harness::new().await;
    let a = harness.sign_in("scope.a@example.test").await;
    let b = harness.sign_in("scope.b@example.test").await;
    let key = Uuid::now_v7();
    let one = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .key(key)
                    .json(&json!({"display_name": "Ann"})),
                a.caller,
            ),
        )
        .await;
    let two = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .key(key)
                    .json(&json!({"display_name": "Bob"})),
                b.caller,
            ),
        )
        .await;
    assert_eq!(one.status, 200);
    assert_eq!(two.status, 200, "another user's key does not collide");
    assert_eq!(two.json()["display_name"], "Bob");
    assert_eq!(two.header("idempotent-replayed"), None);
    let clash = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .key(key)
                    .json(&json!({"display_name": "Bob"})),
                a.caller,
            ),
        )
        .await;
    assert_eq!(clash.status, 409);
    assert_eq!(clash.code(), code::IDEMPOTENCY_MISMATCH);
    let replay = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .key(key)
                    .json(&json!({"display_name": "Ann"})),
                a.caller,
            ),
        )
        .await;
    assert_eq!(replay.status, 200);
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(
        replay.json()["display_name"],
        "Ann",
        "A sees A's stored answer, never B's"
    );

    let missing = harness
        .send(harness.as_user(
            patch("/api/v1/me").json(&json!({"display_name": "No key"})),
            a.caller,
        ))
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.code(), code::IDEMPOTENCY_KEY_REQUIRED);
}

#[tokio::test]
async fn f10_r03_sessions_revoked_list() {
    let harness = Harness::new().await;
    let email = "revoked@example.test";
    let old: SignedIn = harness.sign_in_device(email, "Old").await;
    let recent = harness.sign_in_device(email, "Recent").await;
    let live = harness.sign_in_device(email, "Live").await;
    for caller in [old.caller] {
        let reply = harness
            .send(harness.as_user(post("/api/v1/auth/logout").fresh_key(), caller))
            .await;
        assert_eq!(reply.status, 204);
    }
    harness.clock.advance(20 * 60);
    let reply = harness
        .send(harness.as_user(post("/api/v1/auth/logout").fresh_key(), recent.caller))
        .await;
    assert_eq!(reply.status, 204);

    let default = harness
        .send(harness.as_service(get("/internal/v1/sessions/revoked")))
        .await;
    assert_eq!(default.status, 200);
    let items = default.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1, "the default window is 15 minutes");
    assert_eq!(items[0]["session_id"], recent.caller.session_id.to_string());
    assert_eq!(items[0]["device_id"], recent.caller.device_id.to_string());
    assert_eq!(items[0]["user_id"], recent.caller.user_id.to_string());
    assert!(items[0]["revoked_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(
        text_set(&items[0]),
        ["session_id", "user_id", "device_id", "revoked_at"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );

    let wide = harness
        .send(harness.as_service(get("/internal/v1/sessions/revoked?since_minutes=30")))
        .await;
    let sessions: Vec<_> = wide.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["session_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        sessions,
        [
            old.caller.session_id.to_string(),
            recent.caller.session_id.to_string()
        ],
        "oldest first"
    );
    assert!(!sessions.contains(&live.caller.session_id.to_string()));
    for query in [
        "since_minutes=0",
        "since_minutes=61",
        "since_minutes=abc",
        "since_minutes=-1",
    ] {
        let reply = harness
            .send(harness.as_service(get(&format!("/internal/v1/sessions/revoked?{query}"))))
            .await;
        assert_eq!(reply.status, 422, "{query}");
    }
    let edge = harness
        .send(harness.as_service(get("/internal/v1/sessions/revoked?since_minutes=60")))
        .await;
    assert_eq!(edge.status, 200);
}

#[tokio::test]
async fn t1_15_maintenance_deletes_only_what_is_old() {
    let harness = Harness::new().await;
    let user = harness
        .sign_in("maintenance@example.test")
        .await
        .caller
        .user_id;
    let now = harness.now();
    let hours = |count: i64| Duration::hours(count);
    let days = |count: i64| Duration::days(count);
    let edge = Duration::seconds(1);

    for (label, age) in [
        ("just inside", hours(24) - edge),
        ("just outside", hours(24) + edge),
    ] {
        sqlx::query(
            "INSERT INTO idempotency_keys (scope, method, path, key, request_hash, state, created_at) \
             VALUES ($1, 'POST', $2, $3, $4, 'done', $5)",
        )
        .bind(Uuid::nil())
        .bind(label)
        .bind(Uuid::now_v7())
        .bind(vec![1u8])
        .bind(now - age)
        .execute(&harness.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO otp_codes (challenge_id, email, locale, code_hmac, created_at, expires_at) \
             VALUES ($1, $2, 'en', $3, $4, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(label)
        .bind(vec![1u8])
        .bind(now - age)
        .execute(&harness.pool)
        .await
        .unwrap();
    }

    let sessions: Vec<(&str, Duration, bool)> = vec![
        ("revoked just inside", days(30) - edge, true),
        ("revoked just outside", days(30) + edge, false),
    ];
    let mut devices = Vec::new();
    for (label, age, _) in &sessions {
        let caller = harness.seed_device(user, label, now - days(40)).await;
        sqlx::query("UPDATE sessions SET revoked_at = $2, revoked_reason = 'logout' WHERE id = $1")
            .bind(caller.session_id)
            .bind(now - *age)
            .execute(&harness.pool)
            .await
            .unwrap();
        devices.push(caller);
    }
    let expired_inside = harness
        .seed_device(user, "expired inside", now - days(40))
        .await;
    let expired_outside = harness
        .seed_device(user, "expired outside", now - days(40))
        .await;
    for (caller, age) in [
        (expired_inside, days(30) - edge),
        (expired_outside, days(30) + edge),
    ] {
        sqlx::query("UPDATE sessions SET expires_at = $2 WHERE id = $1")
            .bind(caller.session_id)
            .bind(now - age)
            .execute(&harness.pool)
            .await
            .unwrap();
    }
    let token_session = harness.seed_device(user, "tokens", now).await;
    for (age, rotated) in [
        (days(7) - edge, true),
        (days(7) + edge, true),
        (days(60), false),
    ] {
        sqlx::query(
            "INSERT INTO refresh_tokens (token_hash, session_id, issued_at, rotated_at) VALUES ($1, $2, $3, $4)",
        )
        .bind(Uuid::now_v7().as_bytes().to_vec())
        .bind(token_session.session_id)
        .bind(now - days(60))
        .bind(rotated.then(|| now - age))
        .execute(&harness.pool)
        .await
        .unwrap();
    }

    let deleted = identity::maintenance::run_once(&harness.pool, harness.state.clock.as_ref())
        .await
        .unwrap();
    assert_eq!(deleted.idempotency_keys, 1);
    assert_eq!(deleted.otp_codes, 1);
    assert_eq!(deleted.refresh_tokens, 1);
    assert_eq!(deleted.devices, 2);

    let keys: Vec<String> = sqlx::query_scalar("SELECT path FROM idempotency_keys")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    assert!(keys.contains(&"just inside".to_owned()) && !keys.contains(&"just outside".to_owned()));
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM devices")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    for kept in ["revoked just inside", "expired inside", "tokens"] {
        assert!(names.contains(&kept.to_owned()), "{kept} stays");
    }
    for gone in ["revoked just outside", "expired outside"] {
        assert!(!names.contains(&gone.to_owned()), "{gone} goes");
    }
    let tokens: Vec<bool> = sqlx::query_scalar(
        "SELECT rotated_at IS NULL FROM refresh_tokens WHERE session_id = $1 ORDER BY rotated_at NULLS FIRST",
    )
    .bind(token_session.session_id)
    .fetch_all(&harness.pool)
    .await
    .unwrap();
    assert_eq!(
        tokens,
        [true, false],
        "the unrotated old value stays; the one just inside stays"
    );
}

#[tokio::test]
async fn t1_15_the_session_is_live_after_maintenance_of_a_fresh_account() {
    let harness = Harness::new().await;
    let signed = harness.sign_in("fresh@example.test").await;
    let deleted = identity::maintenance::run_once(&harness.pool, harness.state.clock.as_ref())
        .await
        .unwrap();
    assert_eq!(deleted.devices, 0);
    assert_eq!(harness.refresh_with(&signed.refresh).await.status, 200);
}

fn schema_keys(name: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/api/src/generated/identity.ts");
    let source = std::fs::read_to_string(path).unwrap();
    let start = source.find("    schemas: {").unwrap();
    let marker = format!("\n        {name}: {{\n");
    let begin = start + source[start..].find(&marker).unwrap() + marker.len();
    let mut required = BTreeSet::new();
    let mut optional = BTreeSet::new();
    for line in source[begin..].lines() {
        if line.starts_with("        }") {
            break;
        }
        if let Some(rest) = line.strip_prefix("            ")
            && !rest.starts_with(' ')
            && !rest.starts_with('/')
            && !rest.starts_with('}')
            && let Some((key, _)) = rest.split_once(':')
        {
            match key.strip_suffix('?') {
                Some(key) => optional.insert(key.to_owned()),
                None => required.insert(key.to_owned()),
            };
        }
    }
    (required, optional)
}

/// Every key the generated type requires is there, and no key is outside it. The key set `Jwk`
/// is open by design (`additionalProperties`), so only its required keys are compared.
fn assert_matches_schema(name: &str, value: &Value) {
    let (required, optional) = schema_keys(name);
    assert!(!required.is_empty(), "schema {name} not found");
    let actual = text_set(value);
    assert!(
        required.is_subset(&actual),
        "{name}: missing {:?}",
        required.difference(&actual)
    );
    let allowed: BTreeSet<String> = required.union(&optional).cloned().collect();
    if name != "Jwk" {
        assert!(
            actual.is_subset(&allowed),
            "{name}: extra {:?}",
            actual.difference(&allowed)
        );
    }
}

#[tokio::test]
async fn t1_15_response_shapes_match_the_generated_types() {
    let harness = Harness::new().await;
    let email = "shapes@example.test";
    let asked = harness.request_otp(email).await;
    assert_eq!(asked.status, 202);
    assert_eq!(
        text_set(&asked.json()),
        ["challenge_id", "expires_in", "resend_after"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    let mail_code = harness.mailer.last_code_for(email).unwrap();
    let verified = harness.verify(&challenge, &mail_code).await;
    assert_matches_schema("Session", &verified.json());
    assert_matches_schema("Me", &verified.json()["user"]);
    harness.clock.advance(61);
    let signed = harness.sign_in_device(email, "Second").await;

    let refreshed = harness.refresh_with(&signed.refresh).await;
    assert_matches_schema("Session", &refreshed.json());

    let me = harness
        .send(harness.as_user(get("/api/v1/me"), signed.caller))
        .await;
    assert_matches_schema("Me", &me.json());
    let updated = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .json(&json!({"display_name": "A"})),
                signed.caller,
            ),
        )
        .await;
    assert_matches_schema("Me", &updated.json());

    let list = harness
        .send(harness.as_user(get("/api/v1/me/devices"), signed.caller))
        .await;
    assert_eq!(
        text_set(&list.json()),
        ["items", "next_cursor", "has_more"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    for item in list.json()["items"].as_array().unwrap() {
        assert_matches_schema("Device", item);
    }

    let jwks = harness
        .send(harness.as_service(get("/internal/v1/jwks")))
        .await;
    for key in jwks.json()["keys"].as_array().unwrap() {
        assert_matches_schema("Jwk", key);
    }

    let wrong = harness.verify(&Uuid::now_v7().to_string(), "123456").await;
    assert_matches_schema("Problem", &wrong.json());
    assert_eq!(harness.request_otp(email).await.status, 202);
    let limited = harness.request_otp(email).await;
    assert_matches_schema("Problem", &limited.json());
    assert_eq!(limited.code(), code::OTP_RATE_LIMITED);
    let missing = harness.send(get("/api/v1/me")).await;
    assert_matches_schema("Problem", &missing.json());
    assert_eq!(
        missing.json()["type"],
        "https://errors.local/unauthenticated"
    );

    for reply in [&verified, &refreshed, &me, &list, &asked, &jwks, &wrong] {
        let text = reply.text();
        assert!(
            !text.contains(&mail_code),
            "no answer repeats the sign-in code"
        );
        for secret in [&signed.access, &signed.refresh] {
            assert!(!text.contains(secret.as_str()));
        }
    }
    let trace = Uuid::now_v7().to_string();
    let traced = harness
        .send(get("/api/v1/me").header("X-Trace-Id", &trace))
        .await;
    assert_eq!(traced.header("x-trace-id").as_deref(), Some(trace.as_str()));
    assert_eq!(traced.json()["trace_id"], trace.as_str());
}
