#![cfg(test)]

mod support;

use ai_media::adapters::{AdapterSet, provider_statuses};
use ai_media::domain::profile::Profiles;
use ai_media::secret::Secret;
use common::auth::Role;
use serde_json::{Value, json};
use support::admin::{
    Admin, TASKS, accept, advance_path, cli, discard_path, draft_body, fallback_path, impact_path,
    profiles_path, rollback_path,
};
use support::files::capture_logs;
use support::{Api, Caller, Req, get, post, put};
use uuid::Uuid;

const TASK: &str = "vocab.autofill";
const PROVIDERS: &str = "/api/v1/admin/ai/providers";
const FAKE_KEY: &str = "test-only-key-ABCDEFGHIJKLMNOPQRSTUVWX-Zq9x";

/// Every admin route with a body that would be accepted from an admin.
fn every_call() -> Vec<(Req, Value)> {
    vec![
        (get(TASKS), json!(null)),
        (get(PROVIDERS), json!(null)),
        (get(&profiles_path(TASK)), json!(null)),
        (post(&profiles_path(TASK)), draft_body("m")),
        (
            post(&advance_path(TASK, 2)),
            json!({"expected_stage": "draft"}),
        ),
        (post(&discard_path(TASK, 2)), json!({})),
        (get(&impact_path(TASK, 2)), json!(null)),
        (post(&rollback_path(TASK)), json!({})),
        (put(&fallback_path(TASK)), json!({"version": null})),
    ]
}

async fn footprint(api: &Api) -> (i64, i64, i64, i64) {
    (
        api.db.count("SELECT count(*) FROM ai_profiles").await,
        api.db.count("SELECT count(*) FROM ai_profile_log").await,
        api.db
            .count("SELECT count(*) FROM ai_profile_step_log")
            .await,
        api.db.count("SELECT count(*) FROM ai_task_settings").await,
    )
}

fn with_body(request: Req, body: &Value) -> Req {
    let request = request.fresh_key();
    if body.is_null() {
        request
    } else {
        request.json(body)
    }
}

#[tokio::test]
async fn f14_r02_only_admins_reach_the_ai_calls() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    admin.draft(TASK, "model-two").await;
    let before = footprint(&api).await;
    for role in [Role::Learner, Role::Moderator] {
        for (request, body) in every_call() {
            let request = api.signed(with_body(request, &body), Caller::new(), vec![role], true);
            let reply = api.send(request).await;
            assert_eq!(reply.status, 403, "{role:?}: {}", reply.text());
            assert_eq!(reply.code(), "FORBIDDEN");
        }
    }
    for (request, body) in every_call() {
        let reply = api
            .send(api.as_service(with_body(request, &body), "gateway"))
            .await;
        assert_eq!(reply.status, 401, "{}", reply.text());
    }
    for (request, body) in every_call() {
        let reply = api.send(with_body(request, &body)).await;
        assert_eq!(reply.status, 401, "{}", reply.text());
    }
    assert_eq!(footprint(&api).await, before);
}

async fn providers_with(key: &str) -> (Api, String, String) {
    let key = Secret::new(key.to_owned());
    let providers = provider_statuses(&AdapterSet::fake(), Some(&key));
    let api = Api::with_setup(Profiles::built_in(), providers).await;
    let (logs, _guard) = capture_logs();
    let reply = Admin::new(&api).get(PROVIDERS).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let text = reply.text();
    let logged = logs.text();
    (api, text, logged)
}

#[tokio::test]
async fn f14_r02_only_four_key_characters_leave_the_service() {
    let (api, body, logs) = providers_with(FAKE_KEY).await;
    let value: Value = serde_json::from_str(&body).unwrap();
    let items = value["items"].as_array().unwrap();
    let claude = items
        .iter()
        .find(|item| item["provider"] == "claude")
        .unwrap();
    assert_eq!(claude["key_last4"], "Zq9x");
    assert_eq!(claude["capabilities"], json!(["llm"]));
    assert_eq!(claude["configured"], false);
    let fake = items
        .iter()
        .find(|item| item["provider"] == "fake")
        .unwrap();
    assert_eq!(fake["configured"], true);
    assert_eq!(fake["key_last4"], Value::Null);
    assert_eq!(fake["capabilities"], json!(["llm", "stt", "tts"]));
    for text in [&body, &logs, &format!("{:?}", api.state.providers)] {
        for start in 0..=FAKE_KEY.len() - 5 {
            assert!(
                !text.contains(&FAKE_KEY[start..start + 5]),
                "more than four characters of the key: {text}"
            );
        }
    }

    let (_, body, _) = providers_with("short-key-1").await;
    let value: Value = serde_json::from_str(&body).unwrap();
    for item in value["items"].as_array().unwrap() {
        assert_eq!(item["key_last4"], Value::Null, "{item}");
    }
    assert!(!body.contains("ey-1"), "{body}");
}

#[tokio::test]
async fn f14_r11_every_ai_task_is_listed_with_its_active_profile() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let reply = admin.get(TASKS).await;
    let items = reply.json()["items"].as_array().unwrap().clone();
    let expected: Vec<&str> = ai_media::domain::kinds::KINDS
        .iter()
        .filter(|kind| kind.capability.needs_profile())
        .map(|kind| kind.name)
        .collect();
    let listed: Vec<&str> = items
        .iter()
        .map(|item| item["task"].as_str().unwrap())
        .collect();
    assert_eq!(listed, expected);
    let task = admin.task(TASK).await;
    assert_eq!(task["capability"], "llm");
    assert_eq!(task["grading"], false);
    assert_eq!(task["shadow_supported"], true);
    assert_eq!(task["candidate"], Value::Null);
    assert_eq!(task["fallback_version"], Value::Null);
    assert_eq!(task["active"]["version"], 1);
    assert_eq!(task["active"]["model"], "fake-llm");
    assert_eq!(admin.task("stt.words").await["capability"], "stt");
    for unsupported in [
        "grammar.exercises",
        "import.classify",
        "import.trap_mark",
        "import.answer_suggest",
        "stt.words",
        "tts.synthesize",
    ] {
        assert_eq!(
            admin.task(unsupported).await["shadow_supported"],
            false,
            "{unsupported}"
        );
    }
}

#[tokio::test]
async fn f14_r02_a_draft_changes_nothing() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let mut body = draft_body("model-two");
    body["params"] = json!({"temperature": 0.2});
    body["reason"] = json!("try it");
    let reply = admin.post(&profiles_path(TASK), &body).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let made = reply.json();
    assert_eq!(made["version"], 2);
    assert_eq!(made["stage"], "draft");
    assert_eq!(made["active"], false);
    assert_eq!(made["ever_active"], false);
    assert_eq!(made["params"], json!({"temperature": 0.2}));
    assert_eq!(made["reason"], "try it");
    assert_eq!(made["created_by"], admin.caller.user_id.to_string());
    assert_eq!(made["steps"][0]["step"], "draft");
    assert_eq!(admin.active_version(TASK).await, 1);
    let job = accept(&api, TASK, Some(Uuid::now_v7())).await;
    assert_eq!(api.column_i32(job, "profile_version").await, 1);

    let list = admin.get(&profiles_path(TASK)).await.json();
    let listed: Vec<(u64, &str)> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["version"].as_u64().unwrap(),
                item["stage"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(listed, [(2, "draft"), (1, "active")]);

    let before = footprint(&api).await;
    let mut wrong = draft_body("m");
    wrong["provider"] = json!("whisper_local");
    let reply = admin.post(&profiles_path(TASK), &wrong).await;
    assert_eq!(reply.status, 422, "{}", reply.text());
    assert_eq!(reply.code(), "CAPABILITY_MISSING");
    for (field, value) in [
        ("model", json!("two words")),
        ("prompt_version", json!(99)),
        ("mode", json!("soon")),
        ("params", json!({"api_key": "x"})),
        ("reason", json!("x".repeat(201))),
        ("extra", json!(1)),
    ] {
        let mut bad = draft_body("m");
        bad[field] = value;
        let reply = admin.post(&profiles_path(TASK), &bad).await;
        assert_eq!(reply.status, 422, "{field}: {}", reply.text());
        assert_eq!(reply.code(), "VALIDATION_FAILED", "{field}");
    }
    let unknown = admin
        .post(&profiles_path("import.page_split"), &draft_body("m"))
        .await;
    assert_eq!(unknown.status, 404, "{}", unknown.text());
    assert_eq!(footprint(&api).await, before);
}

#[tokio::test]
async fn f14_r02_a_write_sent_twice_with_one_key_counts_once() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let key = Uuid::now_v7();
    let path = profiles_path(TASK);
    let first = admin
        .send_with_key(post(&path), key, &draft_body("m"))
        .await;
    let second = admin
        .send_with_key(post(&path), key, &draft_body("m"))
        .await;
    assert_eq!(
        (first.status, second.status),
        (201, 201),
        "{}",
        second.text()
    );
    assert_eq!(first.json(), second.json());
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM ai_profiles WHERE task = 'vocab.autofill'")
            .await,
        2
    );
    let other = admin
        .send_with_key(post(&path), key, &draft_body("n"))
        .await;
    assert_eq!(other.status, 409, "{}", other.text());
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
    let elsewhere = admin
        .send_with_key(post(&rollback_path(TASK)), key, &json!({}))
        .await;
    assert_eq!(elsewhere.status, 409, "{}", elsewhere.text());
    let without = api.signed(
        post(&path).json(&draft_body("m")),
        admin.caller,
        vec![Role::Admin],
        true,
    );
    let without = api.send(without).await;
    assert_eq!(without.status, 400, "{}", without.text());
    assert_eq!(without.code(), "IDEMPOTENCY_KEY_REQUIRED");
}

#[tokio::test]
async fn f14_r07_dangerous_calls_need_step_up() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    admin.draft(TASK, "model-two").await;
    let before = footprint(&api).await;
    for (request, body) in [
        (
            post(&advance_path(TASK, 2)),
            json!({"expected_stage": "draft"}),
        ),
        (post(&rollback_path(TASK)), json!({})),
        (put(&fallback_path(TASK)), json!({"version": 1})),
    ] {
        let request = api.signed(
            request.fresh_key().json(&body),
            admin.caller,
            vec![Role::Admin],
            false,
        );
        let reply = api.send(request).await;
        assert_eq!(reply.status, 403, "{}", reply.text());
        assert_eq!(reply.code(), "STEP_UP_REQUIRED");
    }
    assert_eq!(footprint(&api).await, before);
    assert_eq!(admin.stage(TASK, 2).await, "draft");
}

#[tokio::test]
async fn f14_r03_a_dropped_draft_stays_dropped() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, "model-two").await;
    admin.walk(TASK, version, "shadow").await;
    let reply = admin.post(&discard_path(TASK, version), &json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["stage"], "discarded");
    assert_eq!(admin.task(TASK).await["candidate"], Value::Null);
    let again = admin.post(&discard_path(TASK, version), &json!({})).await;
    assert_eq!(again.status, 200, "{}", again.text());
    let advance = admin
        .advance(TASK, version, &json!({"expected_stage": "shadow"}))
        .await;
    assert_eq!(advance.status, 409, "{}", advance.text());
    assert_eq!(advance.code(), "STAGE_CHANGED");
    let active = admin.post(&discard_path(TASK, 1), &json!({})).await;
    assert_eq!(active.status, 409, "{}", active.text());
    assert_eq!(active.code(), "VERSION_WAS_ACTIVE");
    let missing = admin.post(&discard_path(TASK, 9), &json!({})).await;
    assert_eq!(missing.status, 404, "{}", missing.text());
}

#[tokio::test]
async fn f14_r12_rollback_goes_back_to_the_version_before() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let nothing = admin.post(&rollback_path(TASK), &json!({})).await;
    assert_eq!(nothing.status, 409, "{}", nothing.text());
    assert_eq!(nothing.code(), "NOTHING_TO_GO_BACK");
    let (code, _, err) = cli(&api, &["set", TASK, "--model", "model-two"]).await;
    assert_eq!(code, 0, "{err}");
    let draft = admin.draft(TASK, "model-three").await;

    let never = admin
        .post(&rollback_path(TASK), &json!({"to_version": draft}))
        .await;
    assert_eq!(never.status, 409, "{}", never.text());
    assert_eq!(never.code(), "NEVER_ACTIVE");
    let (code, _, err) = cli(&api, &["rollback", TASK, "--to", "3"]).await;
    assert_eq!(code, 1, "{err}");
    let missing = admin
        .post(&rollback_path(TASK), &json!({"to_version": 9}))
        .await;
    assert_eq!(missing.status, 404, "{}", missing.text());
    assert_eq!(admin.active_version(TASK).await, 2);

    let back = admin
        .post(&rollback_path(TASK), &json!({"reason": "worse"}))
        .await;
    assert_eq!(back.status, 200, "{}", back.text());
    assert_eq!(back.json()["active"]["version"], 1);
    assert_eq!(admin.stage(TASK, 2).await, "retired");
    assert_eq!(admin.version(TASK, 2).await["ever_active"], true);
    let actor: String = sqlx::query_scalar(
        "SELECT actor FROM ai_profile_log WHERE action = 'rollback' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(actor, admin.caller.user_id.to_string());
    let forward = admin
        .post(&rollback_path(TASK), &json!({"to_version": 2}))
        .await;
    assert_eq!(forward.json()["active"]["version"], 2, "{}", forward.text());
}

async fn audit_rows(api: &Api) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('actor_id', actor_id, 'actor_role', actor_role, \
             'action', action, 'target_type', target_type, 'target_id', target_id, \
             'before', before, 'after', after, 'reason', reason) \
         FROM audit_log ORDER BY id",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f14_r06_each_admin_write_logs_once() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let row = |action: &str, target: &str, id: &str, before: Value, after: Value| {
        json!({
            "actor_id": admin.caller.user_id,
            "actor_role": "admin",
            "action": action,
            "target_type": target,
            "target_id": id,
            "before": before,
            "after": after,
            "reason": null,
        })
    };
    let profile = |action: &str, version: u64, before: Value, after: Value| {
        let id = format!("{TASK}:{version}");
        row(action, "ai_profile", &id, before, after)
    };
    let task =
        |action: &str, before: Value, after: Value| row(action, "ai_task", TASK, before, after);

    // Nothing that is refused is written.
    let bad = admin
        .post(&advance_path(TASK, 9), &json!({"expected_stage": "draft"}))
        .await;
    assert_eq!(bad.status, 404, "{}", bad.text());
    let nothing = admin.post(&rollback_path(TASK), &json!({})).await;
    assert_eq!(nothing.status, 409, "{}", nothing.text());
    assert_eq!(audit_rows(&api).await, Vec::<Value>::new());

    let mut body = draft_body("model-two");
    body["reason"] = json!("cheaper");
    let key = Uuid::now_v7();
    for _ in 0..2 {
        let made = admin
            .send_with_key(post(&profiles_path(TASK)), key, &body)
            .await;
        assert_eq!(made.status, 201, "{}", made.text());
    }
    let after = json!({
        "provider": body["provider"],
        "model": "model-two",
        "prompt_version": body["prompt_version"],
        "mode": body["mode"],
    });
    let mut created = profile("ai.profile_create", 2, Value::Null, after);
    created["reason"] = json!("cheaper");
    assert_eq!(audit_rows(&api).await, std::slice::from_ref(&created));

    let started = admin
        .advance(TASK, 2, &json!({"expected_stage": "draft"}))
        .await;
    assert_eq!(started.status, 200, "{}", started.text());
    let stale = admin
        .advance(TASK, 2, &json!({"expected_stage": "draft"}))
        .await;
    assert_eq!(stale.status, 409, "{}", stale.text());
    assert_eq!(
        audit_rows(&api).await[1..],
        [profile(
            "ai.profile_advance",
            2,
            json!({"stage": "draft"}),
            json!({"stage": "capability"}),
        )]
    );

    admin.walk(TASK, 2, "active").await;
    let walked = audit_rows(&api).await;
    assert_eq!(walked.len(), 6);
    assert_eq!(walked[5]["after"], json!({"stage": "active"}));

    for _ in 0..2 {
        let chosen = admin
            .put(&fallback_path(TASK), &json!({"version": 1}))
            .await;
        assert_eq!(chosen.status, 200, "{}", chosen.text());
    }
    let cleared = admin
        .put(&fallback_path(TASK), &json!({"version": null}))
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.text());

    let third = admin.draft(TASK, "model-three").await;
    for _ in 0..2 {
        let dropped = admin.post(&discard_path(TASK, third), &json!({})).await;
        assert_eq!(dropped.status, 200, "{}", dropped.text());
    }
    let back = admin
        .post(&rollback_path(TASK), &json!({"reason": "worse"}))
        .await;
    assert_eq!(back.status, 200, "{}", back.text());

    let rows = audit_rows(&api).await;
    let mut rolled_back = task("ai.rollback", json!({"version": 2}), json!({"version": 1}));
    rolled_back["reason"] = json!("worse");
    assert_eq!(rows.len(), 11, "{rows:#?}");
    assert_eq!(
        rows[6..8],
        [
            task("ai.fallback", Value::Null, json!({"fallback_version": 1})),
            task("ai.fallback", json!({"fallback_version": 1}), Value::Null),
        ]
    );
    assert_eq!(rows[8]["action"], "ai.profile_create");
    assert_eq!(
        rows[9..],
        [
            profile(
                "ai.profile_discard",
                third,
                json!({"stage": "draft"}),
                json!({"stage": "discarded"}),
            ),
            rolled_back,
        ]
    );
}

#[tokio::test]
async fn f14_r06_only_an_admin_reads_the_ai_audit_log() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    admin.draft(TASK, "model-two").await;
    let path = "/api/v1/admin/audit/ai-media";
    for role in [Role::Learner, Role::Moderator] {
        let request = api.signed(get(path), Caller::new(), vec![role], true);
        let refused = api.send(request).await;
        assert_eq!(refused.status, 403, "{}", refused.text());
    }
    let page = admin.get(path).await;
    assert_eq!(page.status, 200, "{}", page.text());
    assert_eq!(page.json()["items"][0]["action"], "ai.profile_create");
    assert_eq!(page.json()["next_cursor"], Value::Null);
}
