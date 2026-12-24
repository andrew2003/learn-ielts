#![cfg(test)]

//! Managing accounts and groups, and the record it leaves.

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::auth::Role;
use serde_json::{Value, json};
use support::{Harness, Reply, Req, SignedIn, delete, get, patch, post, put};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const USERS: &str = "/api/v1/admin/users";
const GROUPS: &str = "/api/v1/admin/groups";
const AUDIT: &str = "/api/v1/admin/audit/identity";

async fn admin(harness: &Harness) -> SignedIn {
    harness.staff("first.admin@example.test", "admin").await
}

async fn call(harness: &Harness, staff: &SignedIn, request: Req) -> Reply {
    harness
        .send(harness.as_confirmed_admin(request, staff.caller))
        .await
}

async fn read(harness: &Harness, staff: &SignedIn, path: &str) -> Value {
    let reply = call(harness, staff, get(path)).await;
    assert_eq!(reply.status, 200, "{path}: {}", reply.text());
    reply.json()
}

fn user_path(id: Uuid) -> String {
    format!("{USERS}/{id}")
}

async fn lock(harness: &Harness, staff: &SignedIn, id: Uuid) -> Reply {
    let request = post(&format!("{USERS}/{id}/lock"))
        .fresh_key()
        .json(&json!({"reason": "Shared account"}));
    call(harness, staff, request).await
}

async fn unlock(harness: &Harness, staff: &SignedIn, id: Uuid) -> Reply {
    let request = post(&format!("{USERS}/{id}/unlock"))
        .fresh_key()
        .json(&json!({"reason": "Checked with the owner"}));
    call(harness, staff, request).await
}

async fn set_roles(harness: &Harness, staff: &SignedIn, id: Uuid, roles: Value) -> Reply {
    let request = put(&format!("{USERS}/{id}/roles"))
        .fresh_key()
        .json(&json!({"roles": roles}));
    call(harness, staff, request).await
}

async fn create_group(harness: &Harness, staff: &SignedIn, body: Value) -> Reply {
    call(harness, staff, post(GROUPS).fresh_key().json(&body)).await
}

async fn assign(harness: &Harness, staff: &SignedIn, user: Uuid, groups: Value) -> Reply {
    let request = put(&format!("{USERS}/{user}/groups"))
        .fresh_key()
        .json(&json!({"groups": groups}));
    call(harness, staff, request).await
}

async fn group_id(harness: &Harness, staff: &SignedIn, name: &str) -> Uuid {
    let found = read(harness, staff, GROUPS).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["name"] == name)
        .map(|group| support::parse_uuid(&group["id"]));
    found.unwrap()
}

async fn status_of(harness: &Harness, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&harness.pool)
        .await
        .unwrap()
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

fn keys_of(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn emails(page: &Value) -> Vec<&str> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["email"].as_str().unwrap())
        .collect()
}

fn admin_requests(id: Uuid) -> Vec<Req> {
    let body = json!({"reason": "x"});
    vec![
        get(USERS),
        get(&user_path(id)),
        post(&format!("{USERS}/{id}/lock")).fresh_key().json(&body),
        post(&format!("{USERS}/{id}/unlock"))
            .fresh_key()
            .json(&body),
        put(&format!("{USERS}/{id}/roles"))
            .fresh_key()
            .json(&json!({"roles": ["learner"]})),
        put(&format!("{USERS}/{id}/groups"))
            .fresh_key()
            .json(&json!({"groups": []})),
        get(GROUPS),
        post(GROUPS).fresh_key().json(&json!({"name": "New"})),
        patch(&format!("{GROUPS}/{id}"))
            .fresh_key()
            .json(&json!({"name": "New"})),
        delete(&format!("{GROUPS}/{id}")).fresh_key(),
        get(AUDIT),
    ]
}

#[tokio::test]
async fn f14_r06_only_an_admin_reaches_the_admin_routes() {
    let harness = Harness::new().await;
    let learner = harness.sign_in("learner@example.test").await;
    let moderator = harness.staff("mod@example.test", "moderator").await;

    for (caller, roles) in [
        (learner.caller, vec![Role::Learner]),
        (moderator.caller, vec![Role::Moderator]),
    ] {
        for request in admin_requests(learner.caller.user_id) {
            let reply = harness
                .send(harness.as_roles(request, caller, &roles, true))
                .await;

            assert_eq!(reply.status, 403, "{roles:?}: {}", reply.text());
            assert_eq!(reply.code(), "FORBIDDEN");
        }
    }
    for request in admin_requests(learner.caller.user_id) {
        assert_eq!(harness.send(request).await.status, 401);
    }
    assert_eq!(status_of(&harness, learner.caller.user_id).await, "active");
    assert!(harness.audit_rows().await.is_empty());
}

#[tokio::test]
async fn f14_r07_dangerous_account_calls_need_a_fresh_confirmation() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("learner@example.test").await;
    let id = learner.caller.user_id;

    for request in [
        post(&format!("{USERS}/{id}/lock"))
            .fresh_key()
            .json(&json!({"reason": "x"})),
        post(&format!("{USERS}/{id}/unlock"))
            .fresh_key()
            .json(&json!({"reason": "x"})),
        put(&format!("{USERS}/{id}/roles"))
            .fresh_key()
            .json(&json!({"roles": ["learner"]})),
    ] {
        let reply = harness.send(harness.as_admin(request, staff.caller)).await;

        assert_eq!(reply.status, 403, "{}", reply.text());
        assert_eq!(reply.code(), "STEP_UP_REQUIRED");
    }
    assert_eq!(status_of(&harness, id).await, "active");
    assert!(harness.audit_rows().await.is_empty());
}

#[tokio::test]
async fn f14_r06_admin_views_hold_no_learner_content() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("learner@example.test").await;
    sqlx::query("UPDATE users SET display_name = 'Lan' WHERE id = $1")
        .bind(learner.caller.user_id)
        .execute(&harness.pool)
        .await
        .unwrap();
    let account_keys = [
        "account_type",
        "created_at",
        "display_name",
        "email",
        "groups",
        "id",
        "last_seen_at",
        "locked",
        "roles",
    ];

    let list = read(&harness, &staff, USERS).await;
    for item in list["items"].as_array().unwrap() {
        assert_eq!(keys_of(item), account_keys.into());
    }
    let detail = read(&harness, &staff, &user_path(learner.caller.user_id)).await;
    let mut detail_keys: BTreeSet<&str> = account_keys.into();
    detail_keys.extend(["devices", "locked_reason", "two_factor_enabled"]);
    assert_eq!(keys_of(&detail), detail_keys);
    assert_eq!(detail["display_name"], "Lan");
    assert_eq!(detail["account_type"], "learner");
    assert_eq!(detail["roles"], json!(["learner"]));
    assert_eq!(detail["devices"], 1);
    assert_eq!(detail["two_factor_enabled"], false);
    assert_eq!(detail["locked_reason"], Value::Null);

    let unknown = call(&harness, &staff, get(&user_path(Uuid::now_v7()))).await;
    assert_eq!(unknown.status, 404);
    let malformed = call(&harness, &staff, get(&format!("{USERS}/me"))).await;
    assert_eq!(malformed.status, 404);
}

#[tokio::test]
async fn f14_r06_users_are_found_filtered_and_paged() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let an = harness.sign_in("an_nguyen@example.test").await;
    let anxnguyen = harness.sign_in("anxnguyen@example.test").await;
    let binh = harness.sign_in("binh@example.test").await;
    sqlx::query("UPDATE users SET display_name = 'Thanh Binh' WHERE id = $1")
        .bind(binh.caller.user_id)
        .execute(&harness.pool)
        .await
        .unwrap();

    let all = read(&harness, &staff, USERS).await;
    assert_eq!(
        emails(&all),
        [
            "binh@example.test",
            "anxnguyen@example.test",
            "an_nguyen@example.test",
            "first.admin@example.test"
        ],
        "newest first"
    );
    assert_eq!(all["next_cursor"], Value::Null);

    for (query, found) in [
        ("q=AN_", vec!["an_nguyen@example.test"]),
        ("q=thanh%20b", vec!["binh@example.test"]),
        ("q=example", vec![]),
        ("q=%25", vec![]),
        ("role=admin", vec!["first.admin@example.test"]),
        ("locked=true", vec![]),
        ("role=learner&q=bi", vec!["binh@example.test"]),
    ] {
        let page = read(&harness, &staff, &format!("{USERS}?{query}")).await;
        assert_eq!(emails(&page), found, "{query}");
    }

    lock(&harness, &staff, an.caller.user_id).await;
    let locked = read(&harness, &staff, &format!("{USERS}?locked=true")).await;
    assert_eq!(emails(&locked), ["an_nguyen@example.test"]);
    assert_eq!(locked["items"][0]["locked"], true);
    let pro = group_id(&harness, &staff, "Pro").await;
    let assigned = assign(
        &harness,
        &staff,
        anxnguyen.caller.user_id,
        json!([{"group_id": pro, "expires_at": null}]),
    )
    .await;
    assert_eq!(assigned.status, 200, "{}", assigned.text());
    let members = read(&harness, &staff, &format!("{USERS}?group_id={pro}")).await;
    assert_eq!(emails(&members), ["anxnguyen@example.test"]);

    let first = read(&harness, &staff, &format!("{USERS}?limit=3")).await;
    assert_eq!(emails(&first).len(), 3);
    let cursor = first["next_cursor"].as_str().unwrap();
    let rest = read(
        &harness,
        &staff,
        &format!("{USERS}?limit=3&cursor={cursor}"),
    )
    .await;
    assert_eq!(emails(&rest), ["first.admin@example.test"]);
    assert_eq!(rest["next_cursor"], Value::Null);

    for (query, field) in [
        ("limit=0", "limit"),
        ("limit=101", "limit"),
        ("cursor=nonsense", "cursor"),
        ("role=owner", "role"),
        ("locked=yes", "locked"),
        ("group_id=pro", "group_id"),
        (&*format!("q={}", "a".repeat(101)), "q"),
    ] {
        let reply = call(&harness, &staff, get(&format!("{USERS}?{query}"))).await;
        assert_eq!(reply.status, 422, "{query}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field, "{query}");
    }
}

#[tokio::test]
async fn f14_r06_last_seen_is_the_newest_device_use() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("learner@example.test").await;
    let newest = harness.now() + Duration::hours(5);
    harness
        .seed_device(learner.caller.user_id, "Phone", newest)
        .await;

    let detail = read(&harness, &staff, &user_path(learner.caller.user_id)).await;

    assert_eq!(detail["last_seen_at"], rfc3339(newest));
    assert_eq!(detail["devices"], 2);
}

#[tokio::test]
async fn f14_r06_lock_signs_out_everywhere() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let email = "learner@example.test";
    let first = harness.sign_in_device(email, "Laptop").await;
    let second = harness.sign_in_device(email, "Phone").await;
    let id = first.caller.user_id;
    let key = Uuid::now_v7();
    let request = || {
        post(&format!("{USERS}/{id}/lock"))
            .key(key)
            .json(&json!({"reason": "Shared account"}))
    };

    let locked = call(&harness, &staff, request()).await;

    assert_eq!(locked.status, 200, "{}", locked.text());
    assert_eq!(locked.json()["locked"], true);
    assert_eq!(locked.json()["locked_reason"], "Shared account");
    assert_eq!(locked.json()["devices"], 0);
    for session in [&first, &second] {
        let refused = harness.refresh_with(&session.refresh).await;
        assert_eq!(refused.status, 401, "{}", refused.text());
    }
    let events = harness.events_named("identity.session.revoked.v1").await;
    assert_eq!(events.len(), 2);
    let replay = call(&harness, &staff, request()).await;
    assert_eq!(replay.status, 200);
    assert_eq!(replay.json(), locked.json());
    let again = lock(&harness, &staff, id).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .len(),
        2
    );
    assert_eq!(harness.audit_actions().await, ["user.lock"]);
    let reasons: Vec<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM sessions WHERE user_id = $1")
            .bind(id)
            .fetch_all(&harness.pool)
            .await
            .unwrap();
    assert_eq!(reasons, ["admin", "admin"]);

    let asked = harness.request_otp(email).await;
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    let code = harness.mailer.last_code_for(email).unwrap();
    let refused = harness.verify(&challenge, &code).await;
    assert_eq!(refused.code(), "OTP_INVALID");
    harness.clock.advance(61);

    let unlocked = unlock(&harness, &staff, id).await;
    assert_eq!(unlocked.status, 200, "{}", unlocked.text());
    assert_eq!(unlocked.json()["locked"], false);
    assert_eq!(unlocked.json()["locked_reason"], Value::Null);
    assert_eq!(harness.refresh_with(&first.refresh).await.status, 401);
    harness.sign_in(email).await;
    assert_eq!(harness.audit_actions().await, ["user.lock", "user.unlock"]);
}

async fn asked_code(harness: &Harness, email: &str, account: &str) -> (String, String) {
    let asked = if account == "staff" {
        harness.request_staff_otp(email).await
    } else {
        harness.request_otp(email).await
    };
    assert_eq!(asked.status, 202, "{}", asked.text());
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    (challenge, harness.mailer.last_code_for(email).unwrap())
}

async fn live_sessions(harness: &Harness, id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(id)
        .fetch_one(&harness.pool)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f14_r06_a_sign_in_that_overlaps_a_lock_leaves_no_session() {
    let harness = Arc::new(Harness::new().await);
    let staff = Arc::new(admin(&harness).await);
    let learner = harness.sign_in("learner@example.test").await;
    let moderator = harness.staff("mod@example.test", "moderator").await;

    for (email, account, id) in [
        ("learner@example.test", "learner", learner.caller.user_id),
        ("mod@example.test", "staff", moderator.caller.user_id),
    ] {
        let (challenge, code) = asked_code(&harness, email, account).await;
        let mut gate = harness.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE devices IN EXCLUSIVE MODE")
            .execute(&mut *gate)
            .await
            .unwrap();
        let signing_in = tokio::spawn({
            let harness = harness.clone();
            async move { harness.verify(&challenge, &code).await }
        });
        harness.until_waiting(1, || signing_in.is_finished()).await;
        let locking = tokio::spawn({
            let (harness, staff) = (harness.clone(), staff.clone());
            async move { lock(&harness, &staff, id).await }
        });
        harness.until_waiting(2, || locking.is_finished()).await;

        gate.rollback().await.unwrap();

        let signed_in = signing_in.await.unwrap();
        let locked = locking.await.unwrap();
        assert_eq!(locked.status, 200, "{account}: {}", locked.text());
        assert_eq!(status_of(&harness, id).await, "locked", "{account}");
        assert_eq!(live_sessions(&harness, id).await, 0, "{account}");
        if let Some(refresh) = signed_in.cookie("ielts_rt") {
            assert_eq!(harness.refresh_with(&refresh).await.status, 401);
        }
    }
    let ended: i64 = harness.count("SELECT count(*) FROM sessions").await - 1;
    let events = harness.events_named("identity.session.revoked.v1").await;
    assert_eq!(i64::try_from(events.len()).unwrap(), ended);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f14_r06_a_sign_in_waits_for_a_lock_that_is_under_way() {
    let harness = Arc::new(Harness::new().await);
    let learner = harness.sign_in("learner@example.test").await;
    let moderator = harness.staff("mod@example.test", "moderator").await;

    for (email, account, id) in [
        ("learner@example.test", "learner", learner.caller.user_id),
        ("mod@example.test", "staff", moderator.caller.user_id),
    ] {
        let (challenge, code) = asked_code(&harness, email, account).await;
        let mut locking = harness.pool.begin().await.unwrap();
        sqlx::query("UPDATE users SET status = 'locked' WHERE id = $1")
            .bind(id)
            .execute(&mut *locking)
            .await
            .unwrap();
        let signing_in = tokio::spawn({
            let harness = harness.clone();
            async move { harness.verify(&challenge, &code).await }
        });
        harness.until_waiting(1, || signing_in.is_finished()).await;

        locking.commit().await.unwrap();

        let refused = signing_in.await.unwrap();
        assert_eq!(refused.status, 422, "{account}: {}", refused.text());
        assert_eq!(refused.code(), "OTP_INVALID");
        assert_eq!(live_sessions(&harness, id).await, 1, "only the older one");
    }
}

#[tokio::test]
async fn f14_r06_an_old_admin_token_is_not_enough() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let demoted = harness.staff("demoted@example.test", "admin").await;
    let locked = harness.staff("locked@example.test", "admin").await;
    let changed = set_roles(
        &harness,
        &staff,
        demoted.caller.user_id,
        json!(["moderator"]),
    )
    .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    let done = lock(&harness, &staff, locked.caller.user_id).await;
    assert_eq!(done.status, 200, "{}", done.text());

    for former in [&demoted, &locked] {
        for request in admin_requests(staff.caller.user_id) {
            let reply = call(&harness, former, request).await;

            assert_eq!(reply.status, 403, "{}", reply.text());
            assert_eq!(reply.code(), "FORBIDDEN");
        }
    }
}

#[tokio::test]
async fn f14_r06_an_account_waiting_for_deletion_keeps_that_state() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("leaving@example.test").await;
    let id = learner.caller.user_id;
    sqlx::query("UPDATE users SET status = 'pending_deletion' WHERE id = $1")
        .bind(id)
        .execute(&harness.pool)
        .await
        .unwrap();

    let locked = lock(&harness, &staff, id).await;

    assert_eq!(locked.status, 200, "{}", locked.text());
    assert_eq!(status_of(&harness, id).await, "pending_deletion");
    assert_eq!(harness.refresh_with(&learner.refresh).await.status, 401);
    let unlocked = unlock(&harness, &staff, id).await;
    assert_eq!(unlocked.status, 200);
    assert_eq!(status_of(&harness, id).await, "pending_deletion");
}

#[tokio::test]
async fn f14_r06_the_last_admin_stays() {
    let harness = Harness::new().await;
    let first = admin(&harness).await;
    let id = first.caller.user_id;

    let alone = lock(&harness, &first, id).await;
    assert_eq!(alone.status, 409, "{}", alone.text());
    assert_eq!(alone.code(), "LAST_ADMIN");
    let demoted = set_roles(&harness, &first, id, json!(["moderator"])).await;
    assert_eq!(demoted.status, 409, "{}", demoted.text());
    assert_eq!(demoted.code(), "LAST_ADMIN");
    assert_eq!(status_of(&harness, id).await, "active");
    assert!(harness.audit_rows().await.is_empty());
    assert!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .is_empty()
    );
    let kept = set_roles(&harness, &first, id, json!(["moderator", "admin"])).await;
    assert_eq!(kept.status, 200, "an admin role stays: {}", kept.text());

    let second = harness.staff("second.admin@example.test", "admin").await;
    let gone = lock(&harness, &first, second.caller.user_id).await;
    assert_eq!(gone.status, 200, "{}", gone.text());
    let alone = lock(&harness, &first, id).await;
    assert_eq!(alone.status, 409, "a locked admin does not count");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f14_r06_two_admins_cannot_remove_each_other_at_once() {
    let harness = Harness::new().await;
    let first = admin(&harness).await;
    let second = harness.staff("second.admin@example.test", "admin").await;
    let ids = [first.caller.user_id, second.caller.user_id];

    for round in 0..5 {
        // Both calls are past the check of who is calling before either one changes anything.
        let mut gate = harness.pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM users WHERE id = ANY($1) FOR UPDATE")
            .bind(ids)
            .execute(&mut *gate)
            .await
            .unwrap();
        let release = async {
            harness.until_waiting(2, || false).await;
            gate.rollback().await.unwrap();
        };
        let (left, right, ()) = tokio::join!(
            lock(&harness, &first, second.caller.user_id),
            lock(&harness, &second, first.caller.user_id),
            release,
        );

        let mut outcomes = [left.status, right.status];
        outcomes.sort_unstable();
        assert_eq!(outcomes, [200, 409], "round {round}");
        let active: i64 = harness
            .count("SELECT count(*) FROM users WHERE status = 'active'")
            .await;
        assert_eq!(active, 1, "round {round}");
        sqlx::query("UPDATE users SET status = 'active'")
            .execute(&harness.pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn f14_r08_roles_fit_the_account_type() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("learner@example.test").await;
    let moderator = harness.staff("mod@example.test", "moderator").await;

    for (id, roles) in [
        (learner.caller.user_id, json!(["admin"])),
        (learner.caller.user_id, json!(["learner", "moderator"])),
        (moderator.caller.user_id, json!(["learner"])),
        (moderator.caller.user_id, json!(["learner", "admin"])),
        (moderator.caller.user_id, json!([])),
        (moderator.caller.user_id, json!(["admin", "admin"])),
        (moderator.caller.user_id, json!(["owner"])),
        (moderator.caller.user_id, json!("admin")),
    ] {
        let reply = set_roles(&harness, &staff, id, roles.clone()).await;

        assert_eq!(reply.status, 422, "{roles}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], "roles", "{roles}");
    }
    let unknown = set_roles(&harness, &staff, Uuid::now_v7(), json!(["admin"])).await;
    assert_eq!(unknown.status, 404);
    assert!(harness.audit_rows().await.is_empty());

    let same = set_roles(&harness, &staff, learner.caller.user_id, json!(["learner"])).await;
    assert_eq!(same.status, 200, "{}", same.text());
    assert!(harness.audit_rows().await.is_empty(), "nothing changed");
    assert_eq!(harness.refresh_with(&learner.refresh).await.status, 200);

    let promoted = set_roles(&harness, &staff, moderator.caller.user_id, json!(["admin"])).await;
    assert_eq!(promoted.status, 200, "{}", promoted.text());
    assert_eq!(promoted.json()["roles"], json!(["admin"]));
    assert_eq!(harness.refresh_with(&moderator.refresh).await.status, 401);
    assert_eq!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .len(),
        1
    );
    let change: (Value, Value) =
        sqlx::query_as("SELECT before, after FROM audit_log WHERE action = 'user.roles'")
            .fetch_one(&harness.pool)
            .await
            .unwrap();
    assert_eq!(
        change,
        (json!({"roles": ["moderator"]}), json!({"roles": ["admin"]}))
    );
}

#[tokio::test]
async fn f14_r08_groups_are_managed() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let seeded = read(&harness, &staff, GROUPS).await;
    let names: Vec<&str> = seeded["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Beta", "Free", "Pro"]);
    for group in seeded["items"].as_array().unwrap() {
        assert_eq!(group["limits"], json!({}));
        assert_eq!(group["flags"], json!({}));
        assert_eq!(group["member_count"], 0);
    }

    let made = create_group(
        &harness,
        &staff,
        json!({"name": " Class A ", "limits": {"storage_mb": 500}, "flags": {"speaking": true}}),
    )
    .await;
    assert_eq!(made.status, 201, "{}", made.text());
    assert_eq!(made.json()["name"], "Class A");
    assert_eq!(made.json()["limits"], json!({"storage_mb": 500}));
    let id = made.json()["id"].as_str().unwrap().to_owned();

    for name in ["class a", "PRO"] {
        let taken = create_group(&harness, &staff, json!({"name": name})).await;
        assert_eq!(taken.status, 409, "{name}: {}", taken.text());
        assert_eq!(taken.code(), "NAME_TAKEN");
    }
    for (body, field) in [
        (json!({}), "name"),
        (json!({"name": "  "}), "name"),
        (json!({"name": "n".repeat(61)}), "name"),
        (json!({"name": "X", "limits": {"essays": 1}}), "limits"),
        (json!({"name": "X", "limits": {"storage_mb": -1}}), "limits"),
        (
            json!({"name": "X", "limits": {"storage_mb": "1"}}),
            "limits",
        ),
        (json!({"name": "X", "flags": {"speaking": 1}}), "flags"),
        (json!({"name": "X", "flags": {"two words": true}}), "flags"),
        (json!({"name": "X", "price": 1}), "price"),
    ] {
        let reply = create_group(&harness, &staff, body.clone()).await;
        assert_eq!(reply.status, 422, "{body}: {}", reply.text());
        let named = reply.json()["errors"][0]["field"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(named.starts_with(field), "{body}: {named}");
    }

    let path = format!("{GROUPS}/{id}");
    let changed = call(
        &harness,
        &staff,
        patch(&path)
            .fresh_key()
            .json(&json!({"limits": {"ai_jobs_per_day": 3}})),
    )
    .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_eq!(changed.json()["limits"], json!({"ai_jobs_per_day": 3}));
    assert_eq!(changed.json()["flags"], json!({"speaking": true}));
    assert_eq!(changed.json()["name"], "Class A");
    let clash = call(
        &harness,
        &staff,
        patch(&path).fresh_key().json(&json!({"name": "free"})),
    )
    .await;
    assert_eq!(clash.status, 409, "{}", clash.text());
    let empty = call(&harness, &staff, patch(&path).fresh_key().json(&json!({}))).await;
    assert_eq!(empty.status, 422, "{}", empty.text());
    let unknown = call(
        &harness,
        &staff,
        patch(&format!("{GROUPS}/{}", Uuid::now_v7()))
            .fresh_key()
            .json(&json!({"name": "Y"})),
    )
    .await;
    assert_eq!(unknown.status, 404);

    let learner = harness.sign_in("learner@example.test").await;
    assign(
        &harness,
        &staff,
        learner.caller.user_id,
        json!([{"group_id": id, "expires_at": null}]),
    )
    .await;
    let counted = read(&harness, &staff, GROUPS).await;
    let class = counted["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["name"] == "Class A")
        .unwrap();
    assert_eq!(class["member_count"], 1);
    let in_use = call(&harness, &staff, delete(&path).fresh_key()).await;
    assert_eq!(in_use.status, 409, "{}", in_use.text());
    assert_eq!(in_use.code(), "GROUP_IN_USE");
    assign(&harness, &staff, learner.caller.user_id, json!([])).await;
    let removed = call(&harness, &staff, delete(&path).fresh_key()).await;
    assert_eq!(removed.status, 204, "{}", removed.text());
    let gone = call(&harness, &staff, delete(&path).fresh_key()).await;
    assert_eq!(gone.status, 404);

    assert_eq!(
        harness.audit_actions().await,
        [
            "group.create",
            "group.update",
            "user.groups",
            "user.groups",
            "group.delete"
        ]
    );
}

#[tokio::test]
async fn f14_r08_groups_and_limits() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("learner@example.test").await;
    let user = learner.caller.user_id;
    let free = group_id(&harness, &staff, "Free").await;
    let pro = group_id(&harness, &staff, "Pro").await;
    let beta = group_id(&harness, &staff, "Beta").await;
    for (id, body) in [
        (
            free,
            json!({"limits": {"ai_jobs_per_day": 5, "storage_mb": 100}, "flags": {"speaking": false, "night": true}}),
        ),
        (
            pro,
            json!({"limits": {"ai_jobs_per_day": 20}, "flags": {"speaking": true, "night": false}}),
        ),
        (
            beta,
            json!({"limits": {"speaking_minutes_per_month": 900, "ai_jobs_per_day": 999}, "flags": {"lab": true}}),
        ),
    ] {
        let path = format!("{GROUPS}/{id}");
        let reply = call(&harness, &staff, patch(&path).fresh_key().json(&body)).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    let soon = rfc3339(harness.now() + Duration::seconds(100));

    let past = rfc3339(harness.now() - Duration::seconds(1));
    for (groups, field) in [
        (json!([{"group_id": free, "expires_at": past}]), "groups"),
        (
            json!([{"group_id": Uuid::now_v7(), "expires_at": null}]),
            "groups",
        ),
        (
            json!([{"group_id": free, "expires_at": null}, {"group_id": free, "expires_at": null}]),
            "groups",
        ),
        (json!([{"group_id": free}]), "groups"),
        (
            json!([{"group_id": free, "expires_at": "tomorrow"}]),
            "groups",
        ),
    ] {
        let reply = assign(&harness, &staff, user, groups.clone()).await;
        assert_eq!(reply.status, 422, "{groups}: {}", reply.text());
        let named = reply.json()["errors"][0]["field"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(named.starts_with(field), "{groups}: {named}");
    }
    let unknown = assign(&harness, &staff, Uuid::now_v7(), json!([])).await;
    assert_eq!(unknown.status, 404);

    let assigned = assign(
        &harness,
        &staff,
        user,
        json!([
            {"group_id": free, "expires_at": null},
            {"group_id": pro, "expires_at": null},
            {"group_id": beta, "expires_at": soon},
        ]),
    )
    .await;
    assert_eq!(assigned.status, 200, "{}", assigned.text());
    assert_eq!(
        assigned.json()["groups"],
        json!([
            {"group_id": beta, "name": "Beta", "expires_at": soon},
            {"group_id": free, "name": "Free", "expires_at": null},
            {"group_id": pro, "name": "Pro", "expires_at": null},
        ])
    );

    let limits_path = format!("/internal/v1/users/{user}/limits");
    let limits = || async {
        let reply = harness.send(harness.as_service(get(&limits_path))).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    };
    assert_eq!(
        limits().await,
        json!({
            "user_id": user,
            "limits": {"ai_jobs_per_day": 999, "speaking_minutes_per_month": 900, "storage_mb": 100},
            "flags": {"lab": true, "night": true, "speaking": true},
        })
    );
    let me = harness
        .send(harness.as_user(get("/api/v1/me"), learner.caller))
        .await;
    assert_eq!(me.json()["groups"], json!(["Beta", "Free", "Pro"]));

    harness.clock.advance(101);

    assert_eq!(
        limits().await,
        json!({
            "user_id": user,
            "limits": {"ai_jobs_per_day": 20, "storage_mb": 100},
            "flags": {"night": true, "speaking": true},
        })
    );
    let refreshed = harness.refresh_with(&learner.refresh).await;
    assert_eq!(refreshed.status, 200, "{}", refreshed.text());
    assert_eq!(refreshed.json()["user"]["groups"], json!(["Free", "Pro"]));
    let claims = harness
        .verifier()
        .verify(&refreshed.cookie("ielts_at").unwrap(), harness.now())
        .unwrap();
    assert_eq!(claims.groups, ["Free", "Pro"]);

    let as_person = harness
        .send(harness.as_user(get(&limits_path), learner.caller))
        .await;
    assert_eq!(as_person.status, 401);
    let nobody = harness
        .send(harness.as_service(get(&format!(
            "/internal/v1/users/{}/limits",
            Uuid::now_v7()
        ))))
        .await;
    assert_eq!(nobody.status, 404);
}

#[tokio::test]
async fn f14_r06_each_admin_write_logs_once() {
    let harness = Harness::new().await;
    let staff = admin(&harness).await;
    let learner = harness.sign_in("learner@example.test").await;
    let user = learner.caller.user_id;
    let beta = group_id(&harness, &staff, "Beta").await;
    let odd = create_group(&harness, &staff, json!({"name": "Groupe de Léa"})).await;
    assert_eq!(odd.status, 201, "{}", odd.text());
    let odd = support::parse_uuid(&odd.json()["id"]);

    let writes: Vec<(&str, &str, Value)> = vec![
        ("POST", "lock", json!({"reason": "Shared account"})),
        ("POST", "unlock", json!({"reason": "Checked"})),
        (
            "PUT",
            "groups",
            json!({"groups": [
                {"group_id": beta, "expires_at": null},
                {"group_id": odd, "expires_at": null},
            ]}),
        ),
    ];
    for (method, action, body) in writes {
        let key = Uuid::now_v7();
        let path = format!("{USERS}/{user}/{action}");
        for _ in 0..2 {
            let request = if method == "POST" {
                post(&path)
            } else {
                put(&path)
            };
            let reply = call(&harness, &staff, request.key(key).json(&body)).await;
            assert_eq!(reply.status, 200, "{action}: {}", reply.text());
        }
    }
    let failed = set_roles(&harness, &staff, user, json!(["admin"])).await;
    assert_eq!(failed.status, 422);

    let page = read(&harness, &staff, AUDIT).await;

    let actions: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["action"].as_str().unwrap())
        .collect();
    assert_eq!(
        actions,
        ["user.groups", "user.unlock", "user.lock", "group.create"]
    );
    let locked = &page["items"][2];
    assert_eq!(locked["actor_id"], json!(staff.caller.user_id));
    assert_eq!(locked["actor_role"], "admin");
    assert_eq!(locked["target_type"], "user");
    assert_eq!(locked["target_id"], json!(user));
    assert_eq!(locked["reason"], "Shared account");
    assert_eq!(locked["before"], json!({"locked": false}));
    assert_eq!(locked["after"], json!({"locked": true}));
    assert_eq!(page["items"][0]["after"], json!({"groups": ["Beta", odd]}));
    let text = page.to_string();
    for private in ["learner@example.test", "Groupe", "first.admin"] {
        assert!(!text.contains(private), "the log holds {private}");
    }
    let one = read(
        &harness,
        &staff,
        &format!("{AUDIT}?action=user.lock&limit=1"),
    )
    .await;
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
}
