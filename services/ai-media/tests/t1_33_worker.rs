#![cfg(test)]

mod support;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_media::domain::codes::{JobCode, JobError};
use ai_media::worker::{Registry, WorkerSettings};
use serde_json::{Value, json};
use support::{Api, Caller, Counter, FnHandler, job_body, output, registry_of, saigon};
use tokio::sync::Notify;
use uuid::Uuid;

const KIND: &str = "import.ocr";

async fn wait_for<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..400 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}");
}

fn failing(code: JobCode, retryable: bool, runs: Counter, fail_until: u32) -> Registry {
    registry_of(
        KIND,
        FnHandler::of(move |_| {
            let runs = runs.clone();
            async move {
                if runs.hit() <= fail_until {
                    Err(JobError::new(code, retryable))
                } else {
                    Ok(output("ok"))
                }
            }
        }),
    )
}

#[tokio::test]
async fn f14_r11_provider_fails_twice_then_third_attempt_succeeds() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let runs = Counter::default();
    let worker = api.worker(failing(JobCode::ProviderUnavailable, true, runs.clone(), 2));
    assert_eq!(api.drain(&worker).await, 3);
    assert_eq!(api.state_of(id).await, "succeeded");
    assert_eq!(api.column_i32(id, "attempts").await, 3);
    assert_eq!(runs.get(), 3);
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 1);
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 0);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM job_attempts WHERE finished_at IS NOT NULL")
            .await,
        3
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM job_attempts WHERE code IS NOT NULL")
            .await,
        2
    );
}

#[tokio::test]
async fn f14_r11_provider_fails_three_times_job_is_failed_with_code_and_no_fourth_run() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let runs = Counter::default();
    let worker = api.worker(failing(
        JobCode::ProviderRateLimited,
        true,
        runs.clone(),
        99,
    ));
    assert_eq!(api.drain(&worker).await, 3);
    for _ in 0..3 {
        assert!(!worker.run_once().await.unwrap());
    }
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(
        api.code_of(id).await.as_deref(),
        Some("PROVIDER_RATE_LIMITED")
    );
    assert_eq!(api.retryable_of(id).await, Some(true));
    assert_eq!(runs.get(), 3);
    assert_eq!(api.column_i32(id, "attempts").await, 3);
    let failed = api.events("ai-media.job.failed.v1").await;
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["code"], "PROVIDER_RATE_LIMITED");
    assert_eq!(failed[0]["retryable"], true);
    assert_eq!(failed[0]["job_id"], json!(id));
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 0);
}

#[tokio::test]
async fn f14_r11_permanent_error_fails_at_once() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let runs = Counter::default();
    let worker = api.worker(failing(JobCode::ProviderRejected, false, runs.clone(), 99));
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(api.code_of(id).await.as_deref(), Some("PROVIDER_REJECTED"));
    assert_eq!(api.retryable_of(id).await, Some(false));
    assert_eq!(runs.get(), 1);
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 1);
}

#[tokio::test]
async fn f14_r11_retry_waits_for_run_after() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let runs = Counter::default();
    let settings = Arc::new(WorkerSettings {
        lease: Duration::from_secs(600),
        retry_delays: vec![Duration::from_secs(5), Duration::from_secs(30)],
        poll: Duration::from_millis(20),
    });
    let worker = api.worker_with(
        failing(JobCode::ProviderTimeout, true, runs.clone(), 1),
        settings,
    );
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "queued");
    assert_eq!(api.code_of(id).await.as_deref(), Some("PROVIDER_TIMEOUT"));
    assert!(!worker.run_once().await.unwrap());
    api.clock.advance(4);
    assert!(!worker.run_once().await.unwrap());
    api.clock.advance(1);
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "succeeded");
    assert_eq!(runs.get(), 2);
}

#[tokio::test]
async fn f14_r11_a_retry_after_from_the_provider_sets_the_delay() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let runs = Counter::default();
    let handler = {
        let runs = runs.clone();
        FnHandler::of(move |_| {
            let runs = runs.clone();
            async move {
                if runs.hit() == 1 {
                    Err(JobError::retryable(JobCode::ProviderRateLimited)
                        .after(Duration::from_secs(7)))
                } else {
                    Ok(output("ok"))
                }
            }
        })
    };
    let worker = api.worker_with(
        registry_of(KIND, handler),
        Arc::new(WorkerSettings {
            lease: Duration::from_secs(600),
            retry_delays: vec![Duration::from_secs(100)],
            poll: Duration::from_millis(20),
        }),
    );
    assert!(worker.run_once().await.unwrap());
    api.clock.advance(6);
    assert!(!worker.run_once().await.unwrap());
    api.clock.advance(1);
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "succeeded");
}

#[tokio::test]
async fn f14_r02_cancel_a_queued_job() {
    let api = Api::new().await;
    let user = Caller::new();
    let id = api.create_ok(KIND, Some(user.user_id)).await;
    let reply = api.cancel(user, id).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    assert_eq!(reply.json()["state"], "cancelled");
    assert_eq!(reply.json()["code"], "CANCELLED");
    let events = api.events("ai-media.job.failed.v1").await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["code"], "CANCELLED");
    assert_eq!(events[0]["retryable"], false);
    let runs = Counter::default();
    let worker = api.worker(failing(JobCode::Internal, true, runs.clone(), 0));
    assert_eq!(api.drain(&worker).await, 0);
    assert_eq!(runs.get(), 0);
    let status = api.get_job(user, id).await;
    assert_eq!(status.json()["state"], "cancelled");
    let missing_key = api
        .send(api.as_user(support::post(&format!("/api/v1/jobs/{id}/cancel")), user))
        .await;
    assert_eq!(missing_key.status, 400);
}

#[tokio::test]
async fn f14_r02_cancel_a_running_job_drops_its_result() {
    let api = Api::new().await;
    let user = Caller::new();
    let id = api.create_ok(KIND, Some(user.user_id)).await;
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let saw_cancel = Arc::new(Mutex::new(false));
    let handler = {
        let (started, release, saw_cancel) = (started.clone(), release.clone(), saw_cancel.clone());
        FnHandler::of(move |context| {
            let (started, release, saw_cancel) =
                (started.clone(), release.clone(), saw_cancel.clone());
            async move {
                started.notify_one();
                release.notified().await;
                *saw_cancel.lock().unwrap() = context.is_cancelled().await;
                Ok(output("late"))
            }
        })
    };
    let worker = api.worker(registry_of(KIND, handler));
    let task = tokio::spawn(async move { worker.run_once().await });
    started.notified().await;
    assert_eq!(api.state_of(id).await, "running");
    assert_eq!(api.cancel(user, id).await.status, 202);
    release.notify_one();
    assert!(task.await.unwrap().unwrap());
    assert!(*saw_cancel.lock().unwrap());
    assert_eq!(api.state_of(id).await, "cancelled");
    assert_eq!(api.db.count("SELECT count(*) FROM job_results").await, 0);
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 0);
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 1);
}

#[tokio::test]
async fn f14_r02_cancel_done_job_is_409_and_cancel_twice_is_202() {
    let api = Api::new().await;
    let user = Caller::new();
    let done = api.create_ok(KIND, Some(user.user_id)).await;
    let worker = api.worker(failing(JobCode::Internal, true, Counter::default(), 0));
    api.drain(&worker).await;
    let late = api.cancel(user, done).await;
    assert_eq!((late.status, late.code().as_str()), (409, "ALREADY_DONE"));
    assert_eq!(api.state_of(done).await, "succeeded");
    let failed = api.create_ok(KIND, Some(user.user_id)).await;
    let rejecting = api.worker(failing(
        JobCode::ProviderRejected,
        false,
        Counter::default(),
        99,
    ));
    api.drain(&rejecting).await;
    assert_eq!(api.cancel(user, failed).await.status, 409);
    let queued = api.create_ok(KIND, Some(user.user_id)).await;
    assert_eq!(api.cancel(user, queued).await.status, 202);
    assert_eq!(api.cancel(user, queued).await.status, 202);
    let events = api.events("ai-media.job.failed.v1").await;
    let cancelled = events
        .iter()
        .filter(|event| event["code"] == "CANCELLED")
        .count();
    assert_eq!(cancelled, 1);
}

#[tokio::test]
async fn f14_r02_many_workers_never_run_a_job_twice() {
    let api = Api::new().await;
    let mut ids = Vec::new();
    for _ in 0..30 {
        ids.push(api.create_ok(KIND, None).await);
    }
    let runs: Arc<Mutex<HashMap<Uuid, u32>>> = Arc::default();
    let handler = {
        let runs = runs.clone();
        FnHandler::of(move |context| {
            let runs = runs.clone();
            async move {
                *runs.lock().unwrap().entry(context.id).or_default() += 1;
                tokio::time::sleep(Duration::from_millis(5)).await;
                Ok(output("ok"))
            }
        })
    };
    let registry = Arc::new(registry_of(KIND, handler));
    let mut handles = Vec::new();
    for _ in 0..4 {
        handles.push(
            ai_media::worker::Worker::new(
                api.db.pool.clone(),
                api.clock.clone(),
                api.state.outbox.clone(),
                registry.clone(),
                api.settings(),
                api.wake.clone(),
            )
            .spawn(),
        );
    }
    wait_for("all jobs", || async {
        api.db
            .count("SELECT count(*) FROM jobs WHERE state = 'succeeded'")
            .await
            == 30
    })
    .await;
    for handle in handles {
        handle.abort();
    }
    let runs = runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 30);
    assert!(runs.values().all(|count| *count == 1), "{runs:?}");
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 30);
    assert_eq!(api.db.count("SELECT count(*) FROM job_results").await, 30);
}

#[tokio::test]
async fn f14_r02_expired_lease_job_is_run_again_and_a_late_finish_is_ignored() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let runs = Counter::default();
    let handler = {
        let (started, release, runs) = (started.clone(), release.clone(), runs.clone());
        FnHandler::of(move |_| {
            let (started, release, runs) = (started.clone(), release.clone(), runs.clone());
            async move {
                if runs.hit() == 1 {
                    started.notify_one();
                    release.notified().await;
                    return Ok(output("late"));
                }
                Ok(output("second"))
            }
        })
    };
    let registry = registry_of(KIND, handler);
    let worker_a = api.worker(registry.clone());
    let worker_b = api.worker(registry);
    let stalled = tokio::spawn(async move { worker_a.run_once().await });
    started.notified().await;
    assert!(!worker_b.run_once().await.unwrap());
    api.clock.advance(601);
    assert!(worker_b.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "succeeded");
    assert_eq!(api.column_i32(id, "attempts").await, 2);
    release.notify_one();
    assert!(stalled.await.unwrap().unwrap());
    assert_eq!(api.state_of(id).await, "succeeded");
    let output: Value = sqlx::query_scalar("SELECT output FROM job_results WHERE job_id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(output, json!({"kind": "second"}));
    assert_eq!(api.db.count("SELECT count(*) FROM job_results").await, 1);
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 1);
}

#[derive(Debug, Clone, Copy)]
enum LateOutcome {
    Success,
    RetryableError,
    PermanentError,
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct HolderView {
    state: String,
    locked_by: Option<String>,
    attempts: i32,
    progress: i32,
    step: Option<String>,
    code: Option<String>,
    lease_until: Option<time::OffsetDateTime>,
    run_after: time::OffsetDateTime,
}

async fn holder_view(api: &Api, id: Uuid) -> HolderView {
    sqlx::query_as(
        "SELECT state, locked_by, attempts, progress, step, code, lease_until, run_after \
         FROM jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

/// Worker A stalls past its lease, worker B takes the job and is still inside its handler when A
/// wakes up, reports progress, sets a step and finishes. Nothing A does may touch B's run.
async fn stale_worker_changes_nothing_while_the_new_holder_runs(late: LateOutcome) {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let (started_a, release_a) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (started_b, release_b) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let handler = {
        let notifies = (
            started_a.clone(),
            release_a.clone(),
            started_b.clone(),
            release_b.clone(),
        );
        FnHandler::of(move |context| {
            let (started_a, release_a, started_b, release_b) = notifies.clone();
            async move {
                if context.attempt == 1 {
                    started_a.notify_one();
                    release_a.notified().await;
                    context.report_progress(90).await;
                    context.set_step("late_step").await;
                    return match late {
                        LateOutcome::Success => Ok(output("late")),
                        LateOutcome::RetryableError => {
                            Err(JobError::retryable(JobCode::ProviderUnavailable))
                        }
                        LateOutcome::PermanentError => {
                            Err(JobError::permanent(JobCode::ProviderRejected))
                        }
                    };
                }
                started_b.notify_one();
                release_b.notified().await;
                Ok(output("second"))
            }
        })
    };
    let registry = registry_of(KIND, handler);
    let worker_a = api.worker(registry.clone());
    let worker_b = api.worker(registry);
    let run_a = tokio::spawn(async move { worker_a.run_once().await });
    started_a.notified().await;
    api.clock.advance(601);
    let run_b = tokio::spawn(async move { worker_b.run_once().await });
    started_b.notified().await;

    let held_by_b = holder_view(&api, id).await;
    assert_eq!(held_by_b.state, "running");
    assert_eq!(held_by_b.attempts, 2);
    assert!(held_by_b.locked_by.is_some());

    api.clock.advance(5);
    release_a.notify_one();
    assert!(run_a.await.unwrap().unwrap());

    assert_eq!(holder_view(&api, id).await, held_by_b, "{late:?}");
    assert_eq!(api.db.count("SELECT count(*) FROM job_results").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM outbox_events").await, 0);

    release_b.notify_one();
    assert!(run_b.await.unwrap().unwrap());
    assert_eq!(api.state_of(id).await, "succeeded");
    let output: Value = sqlx::query_scalar("SELECT output FROM job_results WHERE job_id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(output, json!({"kind": "second"}));
    assert_eq!(api.events("ai-media.job.completed.v1").await.len(), 1);
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 0);
    assert_eq!(api.events("ai-media.job.progressed.v1").await.len(), 0);
}

#[tokio::test]
async fn f14_r02_late_finish_of_a_stale_worker_leaves_the_new_holder_alone() {
    for late in [
        LateOutcome::Success,
        LateOutcome::RetryableError,
        LateOutcome::PermanentError,
    ] {
        stale_worker_changes_nothing_while_the_new_holder_runs(late).await;
    }
}

#[tokio::test]
async fn f14_r02_lease_that_expires_on_the_last_attempt_fails_the_job() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    sqlx::query(
        "UPDATE jobs SET state = 'running', attempts = 3, locked_by = 'gone', lease_until = $2 WHERE id = $1",
    )
    .bind(id)
    .bind(api.now() - time::Duration::seconds(1))
    .execute(&api.db.pool)
    .await
    .unwrap();
    let runs = Counter::default();
    let worker = api.worker(failing(JobCode::Internal, true, runs.clone(), 0));
    assert_eq!(api.drain(&worker).await, 0);
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(api.code_of(id).await.as_deref(), Some("LEASE_EXPIRED"));
    assert_eq!(runs.get(), 0);
    let events = api.events("ai-media.job.failed.v1").await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["code"], "LEASE_EXPIRED");
}

#[tokio::test]
async fn f14_r02_kind_without_handler_stays_queued() {
    let api = Api::new().await;
    let ocr = api.create_ok(KIND, None).await;
    let split = api.create_ok("import.page_split", None).await;
    let worker = api.worker(registry_of(
        "import.page_split",
        FnHandler::of(|_| async { Ok(output("split")) }),
    ));
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(api.state_of(ocr).await, "queued");
    assert_eq!(api.state_of(split).await, "succeeded");
    assert_eq!(api.column_i32(ocr, "attempts").await, 0);
    let empty = api.worker(Registry::new());
    assert_eq!(api.drain(&empty).await, 0);
}

#[tokio::test]
async fn f14_r02_priority_now_runs_before_minutes_and_night() {
    let api = Api::new().await;
    api.clock.set(saigon(2, 30, 0));
    let mut order = Vec::new();
    for priority in ["night", "minutes", "now"] {
        let mut body = job_body(KIND, None);
        body["priority"] = json!(priority);
        let reply = api.create("content", &body).await;
        order.push((
            priority,
            reply.json()["job_id"].as_str().unwrap().to_owned(),
        ));
    }
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let handler = {
        let seen = seen.clone();
        FnHandler::of(move |context| {
            let seen = seen.clone();
            async move {
                seen.lock().unwrap().push(context.id.to_string());
                Ok(output("ok"))
            }
        })
    };
    let worker = api.worker(registry_of(KIND, handler));
    api.drain(&worker).await;
    let expected: Vec<String> = ["now", "minutes", "night"]
        .iter()
        .filter_map(|wanted| {
            order
                .iter()
                .find(|(p, _)| p == wanted)
                .map(|(_, id)| id.clone())
        })
        .collect();
    assert_eq!(*seen.lock().unwrap(), expected);
}

#[tokio::test]
async fn f14_r02_state_change_and_event_commit_together() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    sqlx::query("UPDATE jobs SET resource_type = $2 WHERE id = $1")
        .bind(id)
        .bind("x".repeat(20_000))
        .execute(&api.db.pool)
        .await
        .unwrap();
    let worker = api.worker(failing(JobCode::Internal, true, Counter::default(), 0));
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "running");
    assert_eq!(api.column_i32(id, "progress").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM job_results").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM outbox_events").await, 0);
}

#[tokio::test]
async fn f14_r02_events_carry_user_id_and_only_ids_and_codes() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut body = job_body(KIND, Some(user));
    body["input"] = json!({"text": "PRIVATE-INPUT-TEXT"});
    let reply = api.create("content", &body).await;
    let id: Uuid = reply.json()["job_id"].as_str().unwrap().parse().unwrap();
    let handler = FnHandler::of(|context| async move {
        context.report_progress(50).await;
        let mut done = output("PRIVATE-OUTPUT-TEXT");
        done.output = Some(json!({"essay": "PRIVATE-OUTPUT-TEXT"}));
        Ok(done)
    });
    let worker = api.worker(registry_of(KIND, handler));
    api.drain(&worker).await;
    let rows: Vec<(String, Option<Uuid>, String, Value)> =
        sqlx::query_as("SELECT subject, user_id, trace_id, payload FROM outbox_events ORDER BY created_at, event_id")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    let keys = |payload: &Value| {
        let mut keys: Vec<String> = payload.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    let by_name: HashMap<&str, &Value> = rows
        .iter()
        .map(|(name, _, _, payload)| (name.as_str(), payload))
        .collect();
    assert_eq!(
        keys(by_name["ai-media.job.completed.v1"]),
        [
            "job_id",
            "kind",
            "requested_by",
            "resource",
            "result_version"
        ]
    );
    assert_eq!(
        keys(by_name["ai-media.job.progressed.v1"]),
        ["job_id", "kind", "progress"]
    );
    let stored_trace: String = sqlx::query_scalar("SELECT trace_id FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    for (_, row_user, trace, payload) in &rows {
        assert_eq!(*row_user, Some(user));
        assert_eq!(*trace, stored_trace);
        assert!(!payload.to_string().contains("PRIVATE"));
    }
    let dump: String =
        sqlx::query_scalar("SELECT string_agg(payload::text, ' ') FROM outbox_events")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert!(!dump.contains("PRIVATE"));
    let failed = api.create_ok(KIND, Some(user)).await;
    let rejecting = api.worker(failing(
        JobCode::ProviderRejected,
        false,
        Counter::default(),
        99,
    ));
    api.drain(&rejecting).await;
    let events = api.events("ai-media.job.failed.v1").await;
    assert_eq!(
        keys(&events[0]),
        ["code", "job_id", "kind", "resource", "retryable"]
    );
    assert_eq!(events[0]["job_id"], json!(failed));
}

#[tokio::test]
async fn f14_r02_progress_only_goes_up_and_extends_the_lease() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let leases: Arc<Mutex<Vec<time::OffsetDateTime>>> = Arc::default();
    let handler = {
        let (leases, pool, clock) = (leases.clone(), api.db.pool.clone(), api.clock.clone());
        FnHandler::of(move |context| {
            let (leases, pool, clock) = (leases.clone(), pool.clone(), clock.clone());
            async move {
                let read = || async {
                    sqlx::query_scalar::<_, time::OffsetDateTime>(
                        "SELECT lease_until FROM jobs WHERE id = $1",
                    )
                    .bind(context.id)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
                };
                let before = read().await;
                leases.lock().unwrap().push(before);
                for value in [10, 40, 30, 40, 80] {
                    clock.advance(10);
                    context.report_progress(value).await;
                }
                let after = read().await;
                leases.lock().unwrap().push(after);
                context.set_step("reading_pages").await;
                Ok(output("ok"))
            }
        })
    };
    let worker = api.worker(registry_of(KIND, handler));
    api.drain(&worker).await;
    let progress: Vec<i64> = api
        .events("ai-media.job.progressed.v1")
        .await
        .iter()
        .map(|event| event["progress"].as_i64().unwrap())
        .collect();
    assert_eq!(progress, [10, 40, 80]);
    let leases = leases.lock().unwrap().clone();
    assert_eq!(leases[1] - leases[0], time::Duration::seconds(50));
    assert_eq!(api.column_i32(id, "progress").await, 100);
}

#[tokio::test]
async fn f14_r02_step_and_progress_are_shown_to_the_owner() {
    let api = Api::new().await;
    let user = Caller::new();
    let id = api.create_ok(KIND, Some(user.user_id)).await;
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let handler = {
        let (started, release) = (started.clone(), release.clone());
        FnHandler::of(move |context| {
            let (started, release) = (started.clone(), release.clone());
            async move {
                context.set_step("reading_pages").await;
                context.report_progress(40).await;
                started.notify_one();
                release.notified().await;
                Ok(output("ok"))
            }
        })
    };
    let worker = api.worker(registry_of(KIND, handler));
    let task = tokio::spawn(async move { worker.run_once().await });
    started.notified().await;
    let body = api.get_job(user, id).await.json();
    assert_eq!(body["state"], "running");
    assert_eq!(body["step"], "reading_pages");
    assert_eq!(body["progress"], 40);
    release.notify_one();
    task.await.unwrap().unwrap();
    assert_eq!(api.get_job(user, id).await.json()["state"], "succeeded");
}

#[tokio::test]
async fn f14_r02_panicking_handler_does_not_stop_the_worker() {
    let api = Api::new().await;
    let first = api.create_ok(KIND, None).await;
    let second = api.create_ok(KIND, None).await;
    let runs = Counter::default();
    let handler = {
        let runs = runs.clone();
        FnHandler::of(move |_| {
            let runs = runs.clone();
            async move {
                assert!(runs.hit() != 1, "the handler panics on its first run");
                Ok(output("ok"))
            }
        })
    };
    let worker = api.worker(registry_of(KIND, handler));
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(first).await, "queued");
    assert_eq!(api.code_of(first).await.as_deref(), Some("INTERNAL"));
    assert_eq!(api.drain(&worker).await, 2);
    assert_eq!(api.state_of(first).await, "succeeded");
    assert_eq!(api.state_of(second).await, "succeeded");
}

#[tokio::test]
async fn f14_r11_a_hanging_handler_is_stopped_at_the_end_of_the_lease() {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let handler = FnHandler::of(|_| async {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        Ok(output("never"))
    });
    let worker = api.worker_with(
        registry_of(KIND, handler),
        Arc::new(WorkerSettings {
            lease: Duration::from_millis(300),
            retry_delays: vec![Duration::from_secs(100)],
            poll: Duration::from_millis(20),
        }),
    );
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "queued");
    assert_eq!(api.code_of(id).await.as_deref(), Some("INTERNAL"));
}
