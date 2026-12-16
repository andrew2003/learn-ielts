//! The learner disputes the machine's marking of an error and takes it back (F09-R05).

#![cfg(test)]

use crate::support;

use serde_json::json;
use support::{Api, Seed};
use uuid::Uuid;

fn key() -> String {
    Uuid::now_v7().to_string()
}

#[tokio::test]
async fn f09_r05_dispute_is_for_the_owner_only() {
    let api = Api::new().await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let error = Seed::listening(a, api.now()).insert(&api.db).await;
    let path = format!("/api/v1/errors/{error}/dispute");
    // B disputes A's error: the same body as an id that does not exist.
    let other = api.post_as(b, &path, &json!({}), Some(&key())).await;
    let unknown = api
        .post_as(
            b,
            &format!("/api/v1/errors/{}/dispute", Uuid::now_v7()),
            &json!({}),
            Some(&key()),
        )
        .await;
    assert_eq!((other.status, unknown.status), (404, 404));
    assert_eq!(other.code(), unknown.code());
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE disputed_at IS NOT NULL")
            .await,
        0
    );
    // Same for the withdraw, on a row that is disputed by A.
    api.post_as(a, &path, &json!({}), Some(&key())).await;
    let withdraw = api.delete_as(b, &path, Some(&key())).await;
    assert_eq!(withdraw.status, 404);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE disputed_at IS NOT NULL")
            .await,
        1
    );
    // Not a UUID.
    let bad = api
        .post_as(
            a,
            "/api/v1/errors/not-an-id/dispute",
            &json!({}),
            Some(&key()),
        )
        .await;
    assert_eq!(bad.status, 404);
    // No key, or a key that is not a UUID.
    let missing = api.post_as(a, &path, &json!({}), None).await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.code(), "IDEMPOTENCY_KEY_REQUIRED");
    let wrong = api.post_as(a, &path, &json!({}), Some("nope")).await;
    assert_eq!(wrong.status, 400);
    let no_user = api
        .send(
            axum::http::Request::post(&path)
                .header("Idempotency-Key", key())
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(no_user.status, 401);
}

#[tokio::test]
async fn f09_r05_dispute_answer_hides_answers_during_an_exam() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let seed = Seed::listening(user, api.now());
    let error = seed.insert(&api.db).await;
    let path = format!("/api/v1/errors/{error}/dispute");
    let open = api.post_as(user, &path, &json!({}), Some(&key())).await;
    assert_eq!(open.status, 200);
    let body = open.json();
    assert_eq!(body["answers_locked"], false);
    assert_eq!(body["given"], "ten");
    assert_eq!(body["correct"], json!(["nine"]));
    assert_eq!(body["disputed"], true);
    assert_eq!(body["excluded_reason"], "DISPUTED");
    // A list answer is shown as a list.
    sqlx::query("UPDATE error_instances SET given = '[\"A\",\"C\"]'::jsonb")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let list = api.delete_as(user, &path, Some(&key())).await.json();
    assert_eq!(list["given"], json!(["A", "C"]));
    // An exam is open on the section: no answer, no key.
    api.practice.open_exam(&[seed.section_id]);
    api.clock.advance(10);
    let locked = api
        .post_as(user, &path, &json!({}), Some(&key()))
        .await
        .json();
    assert_eq!(locked["answers_locked"], true);
    assert!(locked.get("given").is_none() && locked.get("correct").is_none());
}

#[tokio::test]
async fn f09_r05_dispute_twice_and_withdraw_twice_answer_the_same_state() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let error = Seed::listening(user, api.now()).insert(&api.db).await;
    let path = format!("/api/v1/errors/{error}/dispute");
    let first = api.post_as(user, &path, &json!({}), Some(&key())).await;
    let second = api.post_as(user, &path, &json!({}), Some(&key())).await;
    assert_eq!((first.status, second.status), (200, 200));
    assert_eq!(first.json(), second.json());
    let first = api.delete_as(user, &path, Some(&key())).await;
    let second = api.delete_as(user, &path, Some(&key())).await;
    assert_eq!((first.status, second.status), (200, 200));
    assert_eq!(first.json()["disputed"], false);
    assert_eq!(first.json()["excluded_reason"], serde_json::Value::Null);
    assert_eq!(first.json(), second.json());
}

#[tokio::test]
async fn f09_r05_withdrawing_a_dispute_keeps_another_reason() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut seed = Seed::listening(user, api.now());
    seed.excluded_reason = Some("AI_UNREVIEWED");
    let error = seed.insert(&api.db).await;
    let path = format!("/api/v1/errors/{error}/dispute");
    let disputed = api
        .post_as(user, &path, &json!({}), Some(&key()))
        .await
        .json();
    assert_eq!(disputed["excluded_reason"], "AI_UNREVIEWED");
    assert_eq!(disputed["disputed"], true);
    let withdrawn = api.delete_as(user, &path, Some(&key())).await.json();
    assert_eq!(withdrawn["disputed"], false);
    assert_eq!(withdrawn["excluded_reason"], "AI_UNREVIEWED");
}
