#![cfg(test)]

use crate::support;

use axum::body::Body;
use axum::http::Request;
use common::audit::{self, Actor, Code, Entry};
use common::auth::{InternalClaims, Role};
use common::events::Clock;
use support::Api;
use uuid::Uuid;

const PATH: &str = "/api/v1/admin/audit/learning";

fn as_role(api: &Api, role: Role) -> Request<Body> {
    let claims =
        InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), api.clock.now())
            .with_user(
                Uuid::now_v7(),
                Uuid::now_v7(),
                Uuid::now_v7(),
                vec![role],
                vec![],
            );
    let token = api.internal_key.sign(&claims).unwrap();
    Request::get(PATH)
        .header("X-Internal-Auth", token)
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn f14_r06_only_an_admin_reads_the_learning_audit_log() {
    let api = Api::new().await;
    let entry = Entry {
        actor: Actor::System,
        action: "learning.example",
        target_type: "deck",
        target_id: Code::from(Uuid::now_v7()),
        before: Vec::new(),
        after: Vec::new(),
        reason: None,
    };
    let mut connection = api.db.pool.acquire().await.unwrap();
    audit::record(&mut connection, Uuid::now_v7(), api.clock.now(), &entry)
        .await
        .unwrap();
    drop(connection);

    for role in [Role::Learner, Role::Moderator] {
        let refused = api.send(as_role(&api, role)).await;
        assert_eq!(refused.status, 403, "{role:?}");
    }
    let anonymous = Request::get(PATH).body(Body::empty()).unwrap();
    assert_eq!(api.send(anonymous).await.status, 401);
    let page = api.send(as_role(&api, Role::Admin)).await;
    assert_eq!(page.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&page.bytes).unwrap();
    assert_eq!(body["items"][0]["action"], "learning.example");
}
