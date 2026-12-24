#![cfg(test)]

mod support;

use std::time::Duration;

use ai_media::domain::codes::{JobCode, JobError};
use ai_media::domain::flow::Refusal;
use ai_media::domain::kinds::Priority;
use ai_media::domain::profile::{Profile, Profiles};
use ai_media::store::flow::{self as flow_store, FlowError};
use ai_media::store::jobs::{self, NewJob};
use serde_json::{Value, json};
use support::admin::{Admin, Seen, accept, cli, fallback_path, models_of, scripted};
use support::{Api, registry_of};
use uuid::Uuid;

const TASK: &str = "vocab.autofill";
const MAIN: &str = "main-model";

/// `vocab.autofill` runs `MAIN` with `fake-llm` as its tested fallback.
async fn with_fallback(api: &Api) -> Admin<'_> {
    let admin = Admin::new(api);
    let (code, _, err) = cli(api, &["set", TASK, "--model", MAIN]).await;
    assert_eq!(code, 0, "{err}");
    let reply = admin
        .put(&fallback_path(TASK), &json!({"version": 1}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["fallback_version"], 1);
    admin
}

async fn run(api: &Api, failing: &[&str], error: JobError) -> (Uuid, Seen) {
    let id = accept(api, TASK, None).await;
    let seen = Seen::default();
    let worker = api.worker(registry_of(TASK, scripted(seen.clone(), failing, error)));
    api.drain(&worker).await;
    (id, seen)
}

#[tokio::test]
async fn f14_r03_assist_switches_to_the_fallback_once() {
    let api = Api::new().await;
    with_fallback(&api).await;
    for error in [
        JobError::retryable(JobCode::ProviderUnavailable),
        JobError::retryable(JobCode::ProviderRateLimited).after(Duration::from_secs(600)),
        JobError::retryable(JobCode::ProviderTimeout),
        JobError::permanent(JobCode::ProviderRejected),
    ] {
        let (id, seen) = run(&api, &[MAIN], error).await;
        assert_eq!(api.state_of(id).await, "succeeded", "{error}");
        assert_eq!(models_of(&seen, id), [MAIN, "fake-llm"], "{error}");
        let result = api.result("content", id).await.json();
        assert_eq!(result["meta"]["model"], "fake-llm");
        assert_eq!(api.column_i32(id, "profile_version").await, 2);
    }
    assert!(api.events("ai-media.job.failed.v1").await.is_empty());
}

#[tokio::test]
async fn f14_r03_switching_costs_no_attempt_and_never_goes_back() {
    let api = Api::new().await;
    with_fallback(&api).await;
    let error = JobError::retryable(JobCode::ProviderUnavailable);
    let (id, seen) = run(&api, &[MAIN, "fake-llm"], error).await;
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(
        models_of(&seen, id),
        [MAIN, "fake-llm", "fake-llm", "fake-llm"]
    );
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 1);
}

#[tokio::test]
async fn f14_r03_an_input_error_does_not_switch() {
    let api = Api::new().await;
    with_fallback(&api).await;
    let (id, seen) = run(&api, &[MAIN], JobError::permanent(JobCode::InputInvalid)).await;
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(models_of(&seen, id), [MAIN]);
}

#[tokio::test]
async fn f14_r03_without_a_fallback_nothing_changes() {
    let api = Api::new().await;
    let error = JobError::permanent(JobCode::ProviderRejected);
    let (id, seen) = run(&api, &["fake-llm"], error).await;
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(models_of(&seen, id), ["fake-llm"]);
}

#[tokio::test]
async fn f14_r03_the_fallback_must_be_a_tested_version_that_is_not_active() {
    let api = Api::new().await;
    let admin = with_fallback(&api).await;
    let draft = admin.draft(TASK, "untested").await;
    for (version, status, code) in [
        (json!(draft), 422, "NEVER_ACTIVE"),
        (json!(2), 422, "SAME_AS_ACTIVE"),
        (json!(9), 404, "NOT_FOUND"),
        (json!(0), 422, "VALIDATION_FAILED"),
        (json!("1"), 422, "VALIDATION_FAILED"),
    ] {
        let reply = admin
            .put(&fallback_path(TASK), &json!({"version": version}))
            .await;
        assert_eq!(reply.status, status, "{version}: {}", reply.text());
        assert_eq!(reply.code(), code, "{version}");
    }
    let empty = admin.put(&fallback_path(TASK), &json!({})).await;
    assert_eq!(empty.code(), "VALIDATION_FAILED", "{}", empty.text());
    assert_eq!(admin.task(TASK).await["fallback_version"], 1);

    let (code, _, err) = cli(&api, &["rollback", TASK]).await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        admin.task(TASK).await["fallback_version"],
        Value::Null,
        "a fallback that became active is dropped"
    );
    let set = admin
        .put(&fallback_path(TASK), &json!({"version": 2}))
        .await;
    assert_eq!(set.json()["fallback_version"], 2, "{}", set.text());
    let cleared = admin
        .put(&fallback_path(TASK), &json!({"version": null}))
        .await;
    assert_eq!(cleared.json()["fallback_version"], Value::Null);
}

fn grading_profile(model: &str, version: u32) -> Profile {
    Profile {
        task: "grade.writing".to_owned(),
        model: model.to_owned(),
        version,
        ..Profiles::built_in().active(TASK).unwrap()
    }
}

#[tokio::test]
async fn f14_r03_a_grading_task_has_no_fallback() {
    let api = Api::new().await;
    api.activate(grading_profile("tested", 1)).await;
    api.activate(grading_profile("main", 2)).await;
    let mut transaction = api.db.pool.begin().await.unwrap();
    let refused = flow_store::set_fallback(
        &mut transaction,
        "grade.writing",
        Some(1),
        "tester",
        api.now(),
    )
    .await;
    assert!(
        matches!(
            refused,
            Err(FlowError::Refused(Refusal::GradingHasNoFallback))
        ),
        "{refused:?}"
    );
}

async fn run_after(api: &Api, id: Uuid) -> time::OffsetDateTime {
    sqlx::query_scalar("SELECT run_after FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

/// The next try is `seconds` away. The database keeps microseconds, the clock nanoseconds.
async fn assert_waits(api: &Api, id: Uuid, seconds: i64) {
    let wait = run_after(api, id).await - api.now();
    let off = wait - time::Duration::seconds(seconds);
    assert!(
        off.abs() < time::Duration::milliseconds(1),
        "{wait} is not {seconds} s"
    );
}

/// A grading job, with a fallback in its row that must never be used.
async fn grading_job(api: &Api) -> Uuid {
    let new = NewJob {
        id: Uuid::now_v7(),
        kind: "grade.writing".to_owned(),
        priority: Priority::Now,
        requested_by: "practice".to_owned(),
        user_id: Some(Uuid::now_v7()),
        resource_type: "submission".to_owned(),
        resource_id: Uuid::now_v7(),
        dedupe_key: None,
        idempotency_key: Uuid::now_v7(),
        request_hash: vec![1],
        input: json!({}),
        profile: Some(grading_profile("main", 1)),
        fallback: Some(grading_profile("other-model", 2)),
        shadow: None,
        trace_id: "trace".to_owned(),
        now: api.now(),
    };
    jobs::create(&api.db.pool, &new).await.unwrap();
    new.id
}

#[tokio::test]
async fn f14_r03_grading_waits_and_never_switches() {
    let api = Api::new().await;
    let id = grading_job(&api).await;
    let seen = Seen::default();
    let worker = api.worker(registry_of(
        "grade.writing",
        scripted(
            seen.clone(),
            &["main"],
            JobError::retryable(JobCode::ProviderUnavailable),
        ),
    ));
    for minutes in [1, 5, 15, 30, 30, 30] {
        assert!(worker.run_once().await.unwrap());
        assert_eq!(api.state_of(id).await, "queued", "after {minutes}");
        assert_waits(&api, id, minutes * 60).await;
        api.clock.advance(minutes * 60 - 1);
        assert!(!worker.run_once().await.unwrap(), "too early at {minutes}");
        api.clock.advance(1);
    }
    assert_eq!(api.column_i32(id, "waits").await, 6);
    assert_eq!(
        api.code_of(id).await.as_deref(),
        Some("PROVIDER_UNAVAILABLE")
    );
    assert!(api.events("ai-media.job.failed.v1").await.is_empty());

    api.clock.advance(7 * 24 * 3600);
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 1);
    assert!(models_of(&seen, id).iter().all(|model| model == "main"));
}

#[tokio::test]
async fn f14_r03_grading_waits_as_long_as_the_provider_asks() {
    let api = Api::new().await;
    let id = grading_job(&api).await;
    let error =
        JobError::retryable(JobCode::ProviderRateLimited).after(Duration::from_secs(40 * 60));
    let worker = api.worker(registry_of(
        "grade.writing",
        scripted(Seen::default(), &["main"], error),
    ));
    assert!(worker.run_once().await.unwrap());
    assert_waits(&api, id, 40 * 60).await;
}

#[tokio::test]
async fn f14_r03_grading_fails_as_usual_on_other_errors() {
    let api = Api::new().await;
    let id = grading_job(&api).await;
    let error = JobError::permanent(JobCode::InputInvalid);
    let worker = api.worker(registry_of(
        "grade.writing",
        scripted(Seen::default(), &["main"], error),
    ));
    api.drain(&worker).await;
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(api.column_i32(id, "waits").await, 0);
}
