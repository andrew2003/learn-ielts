//! The internal call that tells `learning` which exam a learner has open.

#![cfg(test)]

mod support;

use serde_json::json;
use support::{Api, Caller, Exam, get};
use uuid::Uuid;

async fn active(api: &Api, user_id: Uuid) -> support::Reply {
    api.send(api.as_service(get(&format!("/internal/v1/users/{user_id}/active-exam"))))
        .await
}

async fn set_state(api: &Api, exam: &Exam, state: &str) {
    let resume = if state == "interrupted" {
        Some("listening")
    } else {
        None
    };
    sqlx::query("UPDATE attempts SET state = $2, resume_state = $3 WHERE id = $1")
        .bind(exam.uuid())
        .bind(state)
        .bind(resume)
        .execute(&api.db.pool)
        .await
        .unwrap();
}

fn section_of(exam: &Exam) -> serde_json::Value {
    exam.snapshot["section_id"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_active_exam_lists_the_open_exam_only() {
    let api = Api::new().await;
    for (state, open) in [
        ("created", true),
        ("sound_check", true),
        ("listening", true),
        ("review_2min", true),
        ("interrupted", true),
        ("submitted", false),
        ("graded", false),
        ("expired", false),
    ] {
        let caller = Caller::new();
        let exam = api.new_exam(caller).await;
        set_state(&api, &exam, state).await;
        let reply = active(&api, caller.user_id).await;
        assert_eq!(reply.status, 200, "{state}: {}", reply.text());
        let body = reply.json();
        if open {
            assert_eq!(body["attempt_id"], json!(exam.id), "{state}");
            assert_eq!(body["section_ids"], json!([section_of(&exam)]), "{state}");
        } else {
            assert_eq!(body["attempt_id"], json!(null), "{state}");
            assert_eq!(body["section_ids"], json!([]), "{state}");
        }
        assert!(body["server_time"].as_str().unwrap().ends_with('Z'));
        assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_a_practice_attempt_and_an_unknown_user_give_the_empty_answer() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    let snapshot = api.serve_snapshot(section);
    api.content
        .answer_answers(Ok(support::answers_body(&snapshot)));
    let created = api
        .call(
            caller,
            support::post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": "practice",
                "target": {"type": "section", "id": section},
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    for user in [caller.user_id, Uuid::now_v7()] {
        let body = active(&api, user).await.json();
        assert_eq!(body["attempt_id"], json!(null));
        assert_eq!(body["section_ids"], json!([]));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_abandoned_attempt_past_its_time_does_not_lock() {
    let api = Api::new().await;

    let late = Caller::new();
    let exam = api.started_exam(late).await;
    let deadline = api.deadline(&exam).await;
    api.clock.set(deadline + time::Duration::seconds(14));
    assert_eq!(
        active(&api, late.user_id).await.json()["attempt_id"],
        json!(exam.id),
        "inside the grace the exam is still open"
    );
    api.clock.set(deadline + time::Duration::seconds(16));
    let body = active(&api, late.user_id).await.json();
    assert_eq!(body["attempt_id"], json!(null));
    assert_eq!(body["section_ids"], json!([]));
    let state: String = sqlx::query_scalar("SELECT state FROM attempts WHERE id = $1")
        .bind(exam.uuid())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(state, "listening", "the call changes nothing");

    let silent = Caller::new();
    let old = api.new_exam(silent).await;
    api.clock.advance(3 * 3600 + 60);
    assert_eq!(
        active(&api, silent.user_id).await.json()["attempt_id"],
        json!(null)
    );
    drop(old);

    let paused = Caller::new();
    let exam = api.started_exam(paused).await;
    set_state(&api, &exam, "interrupted").await;
    api.clock.advance(120);
    assert_eq!(
        active(&api, paused.user_id).await.json()["attempt_id"],
        json!(exam.id)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_active_exam_needs_a_service_token() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.new_exam(caller).await;
    let path = format!("/internal/v1/users/{}/active-exam", caller.user_id);
    assert_eq!(api.send(get(&path)).await.status, 401);
    assert_eq!(api.call(caller, get(&path)).await.status, 401);
    let wrong_key = common::auth::InternalKey::from_base64(&"QUFB".repeat(11)).unwrap();
    let claims = common::auth::InternalClaims::for_service("learning", "t", api.now());
    let token = wrong_key.sign(&claims).unwrap();
    assert_eq!(
        api.send(get(&path).header("X-Internal-Auth", &token))
            .await
            .status,
        401
    );
    let reply = api.send(api.as_service(get(&path))).await;
    assert_eq!(reply.status, 200);
    let text = reply.text();
    for secret in [exam.token.as_str(), "lease", "answer", "accepted"] {
        assert!(!text.contains(secret), "{secret}");
    }
    let bad = api
        .send(api.as_service(get("/internal/v1/users/not-a-uuid/active-exam")))
        .await;
    assert_eq!(bad.status, 404);
}
