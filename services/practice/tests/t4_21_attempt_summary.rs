//! What `learning` reads of an attempt before it ties it to a guided listening session.

#![cfg(test)]

mod support;

use serde_json::json;
use support::{Api, Caller, Reply, get};
use uuid::Uuid;

async fn summary(api: &Api, issuer: &str, user: Uuid, attempt: &str) -> Reply {
    api.send(api.as_service_from(
        get(&format!("/internal/v1/attempts/{attempt}?user_id={user}")),
        issuer,
    ))
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn practice_attempt_summary_is_only_for_its_owner() {
    let api = Api::new().await;
    let owner = Caller::new();
    let section = Uuid::now_v7();
    let snapshot = api.serve_snapshot(section);
    api.content
        .answer_answers(Ok(support::answers_body(&snapshot)));
    let created = api
        .call(
            owner,
            support::post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": "practice",
                "target": {"type": "section", "id": section},
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let attempt_id: String = sqlx::query_scalar("SELECT id::text FROM attempts WHERE user_id = $1")
        .bind(owner.user_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let state: String = sqlx::query_scalar("SELECT state FROM attempts WHERE user_id = $1")
        .bind(owner.user_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();

    let reply = summary(&api, "learning", owner.user_id, &attempt_id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    assert_eq!(
        reply.json(),
        json!({
            "attempt_id": attempt_id,
            "mode": "practice",
            "skill": "listening",
            "state": state,
            "section_id": section,
        }),
        "an attempt that is not graded answers too"
    );

    for (user, attempt) in [
        (Uuid::now_v7(), attempt_id.clone()),
        (owner.user_id, Uuid::now_v7().to_string()),
        (owner.user_id, "nonsense".to_owned()),
    ] {
        let denied = summary(&api, "learning", user, &attempt).await;
        assert_eq!(denied.status, 404, "{}", denied.text());
    }
    for issuer in ["content", "gateway", "ai-media"] {
        let refused = summary(&api, issuer, owner.user_id, &attempt_id).await;
        assert_eq!(refused.status, 403, "{}", refused.text());
    }
    let missing = api
        .send(api.as_service_from(
            get(&format!("/internal/v1/attempts/{attempt_id}")),
            "learning",
        ))
        .await;
    assert_eq!(missing.status, 422, "{}", missing.text());
}
