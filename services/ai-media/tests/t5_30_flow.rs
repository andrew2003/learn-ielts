#![cfg(test)]

mod support;

use std::time::Duration;

use ai_media::domain::codes::{JobCode, JobError};
use ai_media::domain::flow::{self, Refusal, Stage};
use ai_media::domain::profile::{Profile, Profiles};
use ai_media::store::profiles::{self, ProfileStoreError};
use ai_media::store::{flow as flow_store, profiles::history};
use serde_json::{Value, json};
use support::admin::{
    ACTIVATED, Admin, CANDIDATE_MODEL, Seen, accept, advance_path, cli, impact_path, models_of,
    profiles_path, rollback_path, scripted, succeeding,
};
use support::{Api, Caller, job_body, post, registry_of};
use uuid::Uuid;

const TASK: &str = "vocab.autofill";

async fn steps(api: &Api, task: &str, version: i32) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT step, outcome, reason_code FROM ai_profile_step_log \
         WHERE task = $1 AND version = $2 ORDER BY id",
    )
    .bind(task)
    .bind(version)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn shadow_of(api: &Api, id: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT id FROM jobs WHERE shadow_of = $1")
        .bind(id)
        .fetch_optional(&api.db.pool)
        .await
        .unwrap()
}

async fn shadows(api: &Api) -> i64 {
    api.db
        .count("SELECT count(*) FROM jobs WHERE shadow_of IS NOT NULL")
        .await
}

fn step(name: &str, outcome: &str, reason: Option<&str>) -> (String, String, Option<String>) {
    (
        name.to_owned(),
        outcome.to_owned(),
        reason.map(str::to_owned),
    )
}

#[tokio::test]
async fn f14_r03_a_grading_task_cannot_skip_calibration() {
    assert!(flow::is_grading("grade.writing"));
    assert!(flow::is_grading("pronunciation.score"));
    assert!(!flow::is_grading("grammar.feedback"));
    assert!(matches!(
        flow::calibration_step("grade.writing"),
        Err(Refusal::CalibrationRequired)
    ));

    let api = Api::new().await;
    let grading = "grade.writing";
    let profile = Profile {
        task: grading.to_owned(),
        ..Profiles::built_in().active(TASK).unwrap()
    };
    api.activate(profile.clone()).await;
    sqlx::query(
        "INSERT INTO ai_profiles (task, version, provider, model, prompt_version, mode, \
         created_at, created_by) VALUES ($1, 2, 'fake', 'm', 1, 'now', now(), 'test')",
    )
    .bind(grading)
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ai_profile_flow (task, version, stage, started_at, updated_at) \
         VALUES ($1, 2, 'capability', now(), now())",
    )
    .bind(grading)
    .execute(&api.db.pool)
    .await
    .unwrap();

    let mut transaction = api.db.pool.begin().await.unwrap();
    let refused = flow_store::advance(
        &mut transaction,
        &flow_store::Advance {
            task: grading,
            version: 2,
            expected: Stage::Capability,
            percent: flow::DEFAULT_PERCENT,
            shadow_limit: flow::DEFAULT_SHADOW_LIMIT,
            confirm: Some(grading),
            actor: "tester",
        },
        &api.state.providers,
        api.now(),
    )
    .await
    .unwrap();
    assert_eq!(refused, Some(Refusal::CalibrationRequired));
    transaction.commit().await.unwrap();
    assert_eq!(
        steps(&api, grading, 2).await,
        [step("calibration", "fail", Some("CALIBRATION_REQUIRED"))]
    );

    let (code, _, err) = cli(&api, &["set", grading, "--model", "other"]).await;
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("CALIBRATION_REQUIRED"), "{err}");
    let (code, _, _) = cli(&api, &["rollback", grading, "--to", "2"]).await;
    assert_eq!(code, 1);
    let rolled = profiles::rollback(&api.db.pool, grading, Some(2), "t", None, api.now()).await;
    assert!(
        matches!(rolled, Err(ProfileStoreError::NeverActive { .. })),
        "{rolled:?}"
    );
    assert_eq!(
        profiles::active(&api.db.pool, grading)
            .await
            .unwrap()
            .unwrap()
            .version,
        1
    );
    assert_eq!(history(&api.db.pool, grading).await.unwrap().len(), 2);
}

#[tokio::test]
async fn f14_r03_steps_go_in_order_and_are_logged() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, "model-two").await;
    let reply = admin
        .advance(TASK, version, &json!({"expected_stage": "capability"}))
        .await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "STAGE_CHANGED");

    let key = Uuid::now_v7();
    let body = json!({"expected_stage": "draft"});
    let path = advance_path(TASK, version);
    let first = admin.send_with_key(post(&path), key, &body).await;
    let again = admin.send_with_key(post(&path), key, &body).await;
    assert_eq!((first.status, again.status), (200, 200), "{}", again.text());
    assert_eq!(first.json(), again.json());
    assert_eq!(admin.stage(TASK, version).await, "capability");

    for (from, to) in [
        ("capability", "calibration"),
        ("calibration", "shadow"),
        ("shadow", "canary"),
    ] {
        let reply = admin
            .advance(TASK, version, &json!({"expected_stage": from}))
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert_eq!(reply.json()["stage"], to);
    }
    let candidate = admin.task(TASK).await["candidate"].clone();
    assert_eq!(candidate["version"], version);
    assert_eq!(candidate["percent"], 10);
    assert_eq!(candidate["shadow_limit"], 20);

    for confirm in [json!({}), json!({"confirm": "vocab.collocations"})] {
        let mut body = confirm;
        body["expected_stage"] = json!("canary");
        let reply = admin.advance(TASK, version, &body).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
        assert_eq!(reply.code(), "CONFIRMATION_MISMATCH");
    }
    assert_eq!(admin.active_version(TASK).await, 1);
    let reply = admin
        .advance(
            TASK,
            version,
            &json!({"expected_stage": "canary", "confirm": TASK}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["stage"], "active");
    assert_eq!(reply.json()["active"], true);
    assert_eq!(admin.active_version(TASK).await, version);
    assert_eq!(admin.task(TASK).await["candidate"], Value::Null);
    assert_eq!(admin.stage(TASK, 1).await, "retired");

    assert_eq!(
        steps(&api, TASK, 2).await,
        [
            step("draft", "pass", None),
            step("capability", "pass", None),
            step("calibration", "skipped", Some("NOT_GRADING")),
            step("shadow", "pass", None),
            step("canary", "pass", Some("NO_SAMPLE")),
            step("active", "pass", None),
        ]
    );
    let (_, out, _) = cli(&api, &["log", TASK]).await;
    assert!(
        out.contains("activate") && out.contains(&admin.caller.user_id.to_string()),
        "{out}"
    );
    for (field, value) in [("percent", 0), ("percent", 51), ("shadow_limit", 101)] {
        let mut body = json!({"expected_stage": "draft"});
        body[field] = json!(value);
        let reply = admin.advance(TASK, version, &body).await;
        assert_eq!(reply.code(), "VALIDATION_FAILED", "{field}={value}");
    }
}

#[tokio::test]
async fn f14_r03_a_provider_that_is_not_set_up_stops_at_capability() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let mut body = support::admin::draft_body("claude-model");
    body["provider"] = json!("claude");
    let reply = admin.post(&profiles_path(TASK), &body).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let key = Uuid::now_v7();
    let path = advance_path(TASK, 2);
    for _ in 0..2 {
        let reply = admin
            .send_with_key(post(&path), key, &json!({"expected_stage": "draft"}))
            .await;
        assert_eq!(reply.status, 422, "{}", reply.text());
        assert_eq!(reply.code(), "CAPABILITY_MISSING");
    }
    assert_eq!(admin.stage(TASK, 2).await, "draft");
    assert_eq!(
        steps(&api, TASK, 2).await,
        [
            step("draft", "pass", None),
            step("capability", "fail", Some("CAPABILITY_MISSING")),
        ]
    );
}

#[tokio::test]
async fn f14_r03_two_admins_advance_once() {
    let api = Api::new().await;
    let (one, two) = (Admin::new(&api), Admin::new(&api));
    let version = one.draft(TASK, "model-two").await;
    let body = json!({"expected_stage": "draft"});
    let (first, second) = tokio::join!(
        one.advance(TASK, version, &body),
        two.advance(TASK, version, &body)
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{} {}", first.text(), second.text());
    assert_eq!(one.stage(TASK, version).await, "capability");

    let other = one.draft(TASK, "model-three").await;
    let reply = one.advance(TASK, other, &body).await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "CANDIDATE_IN_PROGRESS");

    let task = "vocab.collocations";
    let (a, b) = (one.draft(task, "a").await, one.draft(task, "b").await);
    let (first, second) = tokio::join!(one.advance(task, a, &body), two.advance(task, b, &body));
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{} {}", first.text(), second.text());
}

#[tokio::test]
async fn f14_r03_accepted_jobs_keep_their_profile() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let queued = accept(&api, TASK, None).await;
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    admin.walk(TASK, version, "active").await;
    let after = accept(&api, TASK, None).await;
    let reply = admin.post(&rollback_path(TASK), &json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let last = accept(&api, TASK, None).await;

    let seen = Seen::default();
    let worker = api.worker(registry_of(TASK, succeeding(seen.clone())));
    api.drain(&worker).await;
    assert_eq!(models_of(&seen, queued), ["fake-llm"]);
    assert_eq!(models_of(&seen, after), [CANDIDATE_MODEL]);
    assert_eq!(models_of(&seen, last), ["fake-llm"]);
    assert_eq!(
        api.result("content", after).await.json()["meta"]["model"],
        CANDIDATE_MODEL
    );
}

#[tokio::test]
async fn f14_r03_shadow_jobs_stay_invisible() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    admin
        .walk_with(TASK, version, "shadow", &json!({"shadow_limit": 2}))
        .await;
    let user = Caller::new();
    let body = job_body(TASK, Some(user.user_id));
    let key = Uuid::now_v7();
    let first = api.create_with_key("content", key, &body).await;
    let repeat = api.create_with_key("content", key, &body).await;
    assert_eq!(
        (first.status, repeat.status),
        (202, 202),
        "{}",
        repeat.text()
    );
    assert_eq!(first.json()["profile_version"], 1);
    let first = Uuid::parse_str(first.json()["job_id"].as_str().unwrap()).unwrap();
    assert_eq!(
        shadows(&api).await,
        1,
        "a repeated call makes no second copy"
    );
    let second = accept(&api, TASK, Some(user.user_id)).await;
    let third = accept(&api, TASK, Some(user.user_id)).await;
    assert_eq!(shadows(&api).await, 2, "the cap");
    assert_eq!(shadow_of(&api, third).await, None);

    let shadow = shadow_of(&api, first).await.unwrap();
    assert_eq!(api.column_i32(shadow, "profile_version").await, 2);
    let hidden = api.get_job(user, shadow).await;
    assert_eq!(hidden.status, 404, "{}", hidden.text());
    assert_eq!(api.cancel(user, shadow).await.status, 404);
    assert_eq!(api.result("ai-media", shadow).await.status, 404);
    assert_eq!(api.state_of(shadow).await, "queued");

    let seen = Seen::default();
    let worker = api.worker(registry_of(
        TASK,
        scripted(
            seen.clone(),
            &[CANDIDATE_MODEL],
            JobError::permanent(JobCode::ProviderBadReply),
        ),
    ));
    assert!(worker.run_once().await.unwrap());
    assert_eq!(
        models_of(&seen, first),
        ["fake-llm"],
        "the real jobs go first"
    );
    assert_eq!(api.drain(&worker).await, 4);
    for job in [first, second, third] {
        assert_eq!(api.state_of(job).await, "succeeded");
    }
    assert_eq!(api.state_of(shadow).await, "failed");
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 3);
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 0);
}

#[tokio::test]
async fn f14_r03_shadow_results_are_kept_without_events() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    admin.walk(TASK, version, "shadow").await;
    let real = accept(&api, TASK, None).await;
    let shadow = shadow_of(&api, real).await.unwrap();
    let seen = Seen::default();
    let handler = {
        let seen = seen.clone();
        support::FnHandler::of(move |context| {
            let seen = seen.clone();
            async move {
                context.set_step("working").await;
                context.report_progress(50).await;
                seen.lock().unwrap().push((context.id, String::new()));
                Ok(support::output("x"))
            }
        })
    };
    let worker = api.worker(registry_of(TASK, handler));
    assert_eq!(api.drain(&worker).await, 2);
    assert_eq!(
        api.db.count("SELECT count(*) FROM job_results").await,
        2,
        "the shadow result is stored"
    );
    let events: Vec<Value> =
        sqlx::query_scalar("SELECT payload FROM outbox_events WHERE payload->>'job_id' = $1")
            .bind(shadow.to_string())
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert!(events.is_empty(), "{events:?}");
    assert_eq!(api.events("ai-media.job.progressed.v1").await.len(), 1);
}

#[tokio::test]
async fn f14_r03_a_swept_shadow_job_is_silent() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    admin.walk(TASK, version, "shadow").await;
    let real = accept(&api, TASK, None).await;
    let shadow = shadow_of(&api, real).await.unwrap();
    sqlx::query(
        "UPDATE jobs SET state = 'running', attempts = max_attempts, lease_until = $2 \
         WHERE id = $1",
    )
    .bind(shadow)
    .bind(api.now() - Duration::from_secs(1))
    .execute(&api.db.pool)
    .await
    .unwrap();
    let worker = api.worker(registry_of(TASK, succeeding(Seen::default())));
    api.drain(&worker).await;
    assert_eq!(api.state_of(shadow).await, "failed");
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 0);
}

#[tokio::test]
async fn f14_r03_a_task_that_cannot_run_twice_skips_shadow() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let task = "import.classify";
    let version = admin.draft(task, CANDIDATE_MODEL).await;
    admin.walk(task, version, "shadow").await;
    let logged = steps(&api, task, 2).await;
    assert_eq!(
        logged.last(),
        Some(&step("shadow", "skipped", Some("NOT_SUPPORTED")))
    );
    accept(&api, task, None).await;
    assert_eq!(shadows(&api).await, 0);
}

fn user(number: u128) -> Uuid {
    Uuid::from_u128(number)
}

#[tokio::test]
async fn f14_r03_canary_is_stable_per_user() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    admin
        .walk_with(TASK, version, "canary", &json!({"percent": 50}))
        .await;
    let mut sides = std::collections::BTreeMap::new();
    for number in 1..=30 {
        for _ in 0..2 {
            let id = accept(&api, TASK, Some(user(number))).await;
            let version = api.column_i32(id, "profile_version").await;
            let first = *sides.entry(number).or_insert(version);
            assert_eq!(first, version, "user {number} changed side");
            let expected = if flow::in_canary(TASK, user(number), 50) {
                2
            } else {
                1
            };
            assert_eq!(version, expected, "user {number}");
        }
    }
    assert!(sides.values().any(|side| *side == 1));
    assert!(sides.values().any(|side| *side == 2));
    let nobody = accept(&api, TASK, None).await;
    assert_eq!(api.column_i32(nobody, "profile_version").await, 1);
    assert!(!flow::in_canary(TASK, user(1), 0));
    assert!(flow::in_canary(TASK, user(1), 100));
}

#[tokio::test]
async fn f14_r03_a_candidate_whose_jobs_all_fail_does_not_go_on() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    admin.walk(TASK, version, "shadow").await;
    accept(&api, TASK, None).await;
    let failing = registry_of(
        TASK,
        scripted(
            Seen::default(),
            &[CANDIDATE_MODEL],
            JobError::permanent(JobCode::ProviderBadReply),
        ),
    );
    api.drain(&api.worker(failing.clone())).await;
    let reply = admin
        .advance(TASK, version, &json!({"expected_stage": "shadow"}))
        .await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "SHADOW_FAILED");
    assert_eq!(admin.stage(TASK, version).await, "shadow");
    assert_eq!(
        steps(&api, TASK, 2).await.last(),
        Some(&step("canary", "fail", Some("SHADOW_FAILED")))
    );

    let other = "vocab.collocations";
    let version = admin.draft(other, CANDIDATE_MODEL).await;
    admin
        .walk_with(other, version, "canary", &json!({"percent": 50}))
        .await;
    let chosen = (1..)
        .map(user)
        .find(|id| flow::in_canary(other, *id, 50))
        .unwrap();
    accept(&api, other, Some(chosen)).await;
    let failing = registry_of(
        other,
        scripted(
            Seen::default(),
            &[CANDIDATE_MODEL],
            JobError::permanent(JobCode::ProviderBadReply),
        ),
    );
    api.drain(&api.worker(failing)).await;
    let reply = admin
        .advance(
            other,
            version,
            &json!({"expected_stage": "canary", "confirm": other}),
        )
        .await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "CANARY_FAILED");
    assert_eq!(admin.active_version(other).await, 1);
}

#[tokio::test]
async fn f14_r03_activation_and_rollback_emit_one_event_each() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    assert!(
        api.events(ACTIVATED).await.is_empty(),
        "the seed says nothing"
    );
    let version = admin.draft(TASK, "model-two").await;
    admin.walk(TASK, version, "active").await;
    assert_eq!(
        api.events(ACTIVATED).await,
        [json!({"task": TASK, "profile_version": 2})]
    );
    let key = Uuid::now_v7();
    for _ in 0..2 {
        let reply = admin
            .send_with_key(post(&rollback_path(TASK)), key, &json!({}))
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    assert_eq!(api.events(ACTIVATED).await.len(), 2);
    let (code, _, err) = cli(&api, &["set", TASK, "--model", "model-three"]).await;
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = cli(&api, &["rollback", TASK]).await;
    assert_eq!(code, 0, "{err}");
    let events = api.events(ACTIVATED).await;
    let versions: Vec<u64> = events
        .iter()
        .map(|event| event["profile_version"].as_u64().unwrap())
        .collect();
    assert_eq!(versions, [2, 1, 3, 1]);
}

#[tokio::test]
async fn f14_r03_the_impact_report_compares_the_candidate_with_the_active_version() {
    let api = Api::new().await;
    let admin = Admin::new(&api);
    let version = admin.draft(TASK, CANDIDATE_MODEL).await;
    let empty = admin.get(&impact_path(TASK, version)).await;
    assert_eq!(empty.status, 200, "{}", empty.text());
    let empty = empty.json();
    assert_eq!(empty["active_version"], 1);
    assert_eq!(
        empty["changes"],
        json!([{"field": "model", "from": "fake-llm", "to": CANDIDATE_MODEL}])
    );
    assert_eq!(
        empty["candidate"],
        json!({"jobs": 0, "succeeded": 0, "failed": 0, "avg_input_tokens": null,
               "avg_output_tokens": null, "cost_usd": null})
    );

    admin.walk(TASK, version, "shadow").await;
    accept(&api, TASK, None).await;
    accept(&api, TASK, None).await;
    api.drain(&api.worker(registry_of(TASK, succeeding(Seen::default()))))
        .await;
    let report = admin.get(&impact_path(TASK, version)).await.json();
    for side in ["candidate", "baseline"] {
        assert_eq!(report[side]["jobs"], 2, "{side}: {report}");
        assert_eq!(report[side]["succeeded"], 2, "{side}");
        assert_eq!(report[side]["failed"], 0, "{side}");
        assert_eq!(report[side]["avg_input_tokens"], 100.0, "{side}");
        assert_eq!(report[side]["avg_output_tokens"], 20.0, "{side}");
        assert_eq!(report[side]["cost_usd"], Value::Null, "{side}");
    }
    assert_eq!(report["shadow"], json!({"compared": 2, "same_output": 2}));
    assert_eq!(admin.get(&impact_path(TASK, 9)).await.status, 404);
}
