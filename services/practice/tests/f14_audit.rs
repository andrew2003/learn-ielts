#![cfg(test)]

mod support;

use common::audit::{self, Actor, Code, Entry};
use common::auth::{InternalClaims, Role};
use support::{Api, Req, get};
use uuid::Uuid;

const PATH: &str = "/api/v1/admin/audit/practice";

fn as_role(api: &Api, request: Req, role: Role) -> Req {
    let claims = InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), api.now())
        .with_user(
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            vec![role],
            vec![],
        );
    let token = api.internal_key.sign(&claims).unwrap();
    request.header("X-Internal-Auth", &token)
}

#[tokio::test]
async fn f14_r06_only_an_admin_reads_the_practice_audit_log() {
    let api = Api::new().await;
    let entry = Entry {
        actor: Actor::System,
        action: "practice.example",
        target_type: "attempt",
        target_id: Code::from(Uuid::now_v7()),
        before: Vec::new(),
        after: Vec::new(),
        reason: None,
    };
    let mut connection = api.db.pool.acquire().await.unwrap();
    audit::record(&mut connection, Uuid::now_v7(), api.now(), &entry)
        .await
        .unwrap();
    drop(connection);

    for role in [Role::Learner, Role::Moderator] {
        let refused = api.send(as_role(&api, get(PATH), role)).await;
        assert_eq!(refused.status, 403, "{role:?}");
    }
    assert_eq!(api.send(get(PATH)).await.status, 401);
    let page = api.send(as_role(&api, get(PATH), Role::Admin)).await;
    assert_eq!(page.status, 200);
    assert_eq!(page.json()["items"][0]["action"], "practice.example");
}
