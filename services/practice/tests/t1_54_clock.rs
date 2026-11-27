//! The server clock: start, deadline, heartbeat, pauses, leave and closing by time.

#![cfg(test)]

mod support;

use practice::clock::sweeper;
use serde_json::json;
use sqlx::PgPool;
use support::{Api, Caller, Exam, post};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const GRACE_AND_REVIEW_MS: i64 = 10_000 + 120_000;

async fn state_of(api: &Api, exam: &Exam) -> String {
    let reply = api.status_of(exam.caller, &exam.id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["state"].as_str().unwrap().to_owned()
}

async fn flags_of(pool: &PgPool, exam: &Exam) -> Vec<String> {
    sqlx::query_scalar("SELECT flags FROM attempts WHERE id = $1")
        .bind(exam.uuid())
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r17_exam_start_sets_deadline() {
    let api = Api::new().await;
    let exam = api.new_exam(Caller::new()).await;
    assert_eq!(api.event(&exam, "sound_check_passed", 1).await.status, 200);
    assert_eq!(api.event(&exam, "audio_ready", 2).await.status, 200);
    let before = api.status_of(exam.caller, &exam.id).await.json();
    assert!(before.get("remaining_ms").is_none());
    api.clock.advance(5);
    let started_at = api.now();
    let reply = api.event(&exam, "exam_started", 3).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["state"], "listening");
    let total = exam.audio_total_ms + GRACE_AND_REVIEW_MS;
    assert_eq!(body["remaining_ms"], total);
    let deadline = api.deadline(&exam).await;
    // The database keeps microseconds.
    let expected = started_at + Duration::milliseconds(total);
    assert!((deadline - expected).abs() < Duration::milliseconds(1));
    // The client's own clock never moves the deadline.
    api.clock.advance(20);
    let status = api.status_of(exam.caller, &exam.id).await.json();
    assert_eq!(status["remaining_ms"], total - 20_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r17_event_seq_rules() {
    let api = Api::new().await;
    let exam = api.new_exam(Caller::new()).await;
    let first = api.event(&exam, "sound_check_passed", 1).await;
    let again = api.event(&exam, "sound_check_passed", 1).await;
    assert_eq!((first.status, again.status), (200, 200));
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_events").await, 1);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM attempt_transitions WHERE event = 'sound_check_passed'")
            .await,
        1
    );
    let conflict = api.event(&exam, "audio_ready", 1).await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.code(), "EVENT_SEQ_CONFLICT");
    // The exam cannot start before the audio is ready.
    let early = api.event(&exam, "exam_started", 2).await;
    assert_eq!(early.status, 409);
    assert_eq!(early.code(), "INVALID_TRANSITION");
    assert_eq!(state_of(&api, &exam).await, "sound_check");
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_events").await, 1);
    // Someone else's attempt is a plain 404, a wrong token a lost lease.
    let stranger = Exam {
        caller: Caller::new(),
        ..exam.clone()
    };
    assert_eq!(api.event(&stranger, "audio_ready", 5).await.status, 404);
    let wrong = Exam {
        token: format!("{}x", exam.token),
        ..exam.clone()
    };
    let lost = api.event(&wrong, "audio_ready", 5).await;
    assert_eq!(
        (lost.status, lost.code().as_str()),
        (409, "ATTEMPT_LEASE_LOST")
    );
    // Shapes.
    let bad = api
        .call(
            exam.caller,
            post(&format!("/api/v1/attempts/{}/events", exam.id)).json(&json!({
                "lease_token": exam.token, "type": "nope", "client_ts": "x", "seq": 0,
                "user_id": Uuid::now_v7(),
            })),
        )
        .await;
    assert_eq!(bad.status, 422);
    // Started twice.
    assert_eq!(api.event(&exam, "audio_ready", 3).await.status, 200);
    assert_eq!(api.event(&exam, "exam_started", 4).await.status, 200);
    let twice = api.event(&exam, "exam_started", 5).await;
    assert_eq!(
        (twice.status, twice.code().as_str()),
        (409, "INVALID_TRANSITION")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_signal_lost_three_minutes() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    api.clock.advance(10);
    let beat = api.heartbeat(&exam, Some(5_000)).await;
    assert_eq!(beat.status, 200, "{}", beat.text());
    let deadline = api.deadline(&exam).await;
    api.clock.advance(180);
    let back = api.heartbeat(&exam, None).await;
    assert_eq!(back.status, 200, "{}", back.text());
    let body = back.json();
    assert_eq!(body["state"], "listening");
    assert_eq!(
        body["interruptions"],
        json!({"count": 1, "total_ms": 180_000})
    );
    assert_eq!(body["flags"], json!(["INTERRUPTED"]));
    assert_eq!(body["audio_pos_ms"], 5_000);
    assert_eq!(api.deadline(&exam).await, deadline + Duration::seconds(180));
    // The clock did not run while the signal was gone.
    let full = exam.audio_total_ms + GRACE_AND_REVIEW_MS;
    assert_eq!(body["remaining_ms"], full - 10_000);
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM attempt_transitions WHERE event IN ('interrupt', 'resume')"
            )
            .await,
        2
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r20_thresholds() {
    let api = Api::new().await;
    let mut results = Vec::new();
    for (hidden, visible_again, silence) in [
        (false, false, 29),
        (false, false, 31),
        (true, false, 89),
        (true, false, 91),
        (true, true, 31),
    ] {
        let exam = api.started_exam(Caller::new()).await;
        let mut seq = 4;
        if hidden {
            assert_eq!(api.event(&exam, "tab_hidden", seq).await.status, 200);
            seq += 1;
        }
        if visible_again {
            assert_eq!(api.event(&exam, "tab_visible", seq).await.status, 200);
        }
        api.clock.advance(silence);
        let body = api.heartbeat(&exam, None).await.json();
        results.push(body["interruptions"]["count"].as_i64().unwrap());
        // Back to the start time for the next exam.
        api.clock.advance(-silence);
    }
    assert_eq!(results, [0, 1, 0, 1, 1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_leave_keeps_the_clock_running() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let deadline = api.deadline(&exam).await;
    api.clock.advance(5);
    let left = api.leave(&exam).await;
    assert_eq!(left.status, 204, "{}", left.text());
    assert!(left.bytes.is_empty());
    assert!(api.column(&exam, "left_at").await.is_some());
    api.clock.advance(180);
    let back = api.heartbeat(&exam, None).await;
    assert_eq!(back.status, 200, "{}", back.text());
    let body = back.json();
    assert_eq!(api.deadline(&exam).await, deadline);
    assert_eq!(body["interruptions"], json!({"count": 0, "total_ms": 0}));
    assert_eq!(body["flags"], json!([]));
    let full = exam.audio_total_ms + GRACE_AND_REVIEW_MS;
    assert_eq!(body["remaining_ms"], full - 185_000);
    assert!(api.column(&exam, "left_at").await.is_none());
    // Leave needs no Idempotency-Key, and a wrong token is a lost lease.
    let wrong = Exam {
        token: "ls_nope".to_owned(),
        ..exam.clone()
    };
    assert_eq!(api.leave(&wrong).await.status, 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_interrupt_limit() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let start = api.deadline(&exam).await;
    for (round, expected_total) in [(1, 60_000), (2, 120_000)] {
        api.clock.advance(60);
        let body = api.heartbeat(&exam, None).await.json();
        assert_eq!(
            body["interruptions"],
            json!({"count": round, "total_ms": expected_total})
        );
        assert_eq!(body["flags"], json!(["INTERRUPTED"]));
    }
    assert_eq!(api.deadline(&exam).await, start + Duration::seconds(120));
    api.clock.advance(60);
    let third = api.heartbeat(&exam, None).await.json();
    assert_eq!(
        third["interruptions"],
        json!({"count": 2, "total_ms": 120_000})
    );
    let flags = flags_of(&api.db.pool, &exam).await;
    assert!(flags.contains(&"INTERRUPT_LIMIT_EXCEEDED".to_owned()));
    assert!(flags.contains(&"INTERRUPTED".to_owned()));
    assert_eq!(api.deadline(&exam).await, start + Duration::seconds(120));

    // One gap of 15 minutes with a budget of 10: 10 are credited, the rest ran.
    let long = api.started_exam(Caller::new()).await;
    let long_start = api.deadline(&long).await;
    api.clock.advance(900);
    let body = api.heartbeat(&long, None).await.json();
    assert_eq!(body["state"], "listening");
    assert_eq!(
        body["interruptions"],
        json!({"count": 1, "total_ms": 600_000})
    );
    assert_eq!(
        api.deadline(&long).await,
        long_start + Duration::seconds(600)
    );
    let flags = flags_of(&api.db.pool, &long).await;
    assert!(
        flags.contains(&"INTERRUPT_LIMIT_EXCEEDED".to_owned()),
        "{flags:?}"
    );
    assert!(flags.contains(&"INTERRUPTED".to_owned()));
    let full = long.audio_total_ms + GRACE_AND_REVIEW_MS;
    assert_eq!(body["remaining_ms"], full - 300_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_budget_runs_out_offline() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let start = api.deadline(&exam).await;
    api.clock.advance(31);
    let tick = sweeper::run_once(&api.state).await;
    assert_eq!(tick.failed, 0);
    assert_eq!(state_of(&api, &exam).await, "interrupted");
    let paused = api.status_of(exam.caller, &exam.id).await.json();
    let frozen = paused["remaining_ms"].as_i64().unwrap();
    api.clock.advance(300);
    sweeper::run_once(&api.state).await;
    assert_eq!(state_of(&api, &exam).await, "interrupted");
    assert_eq!(
        api.status_of(exam.caller, &exam.id).await.json()["remaining_ms"],
        frozen
    );
    // The budget (600 s from the start of the pause) is used up while still offline.
    api.clock.advance(400);
    sweeper::run_once(&api.state).await;
    assert_eq!(state_of(&api, &exam).await, "listening");
    assert_eq!(api.deadline(&exam).await, start + Duration::seconds(600));
    assert!(
        flags_of(&api.db.pool, &exam)
            .await
            .contains(&"INTERRUPT_LIMIT_EXCEEDED".to_owned())
    );
    // Later the clock closes the attempt at its deadline.
    api.clock.advance(exam.audio_total_ms / 1000 + 130 + 16);
    sweeper::run_once(&api.state).await;
    assert_eq!(state_of(&api, &exam).await, "graded");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_review_state_resumes_to_review() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    api.clock.advance(20);
    let ended = api.event(&exam, "audio_ended", 4).await;
    assert_eq!(ended.status, 200, "{}", ended.text());
    let body = ended.json();
    assert_eq!(body["state"], "review_2min");
    assert_eq!(body["remaining_ms"], 120_000);
    api.clock.advance(10);
    assert_eq!(api.heartbeat(&exam, None).await.status, 200);
    api.clock.advance(60);
    let back = api.heartbeat(&exam, None).await.json();
    assert_eq!(back["state"], "review_2min");
    assert_eq!(back["remaining_ms"], 110_000);
    assert_eq!(back["interruptions"]["count"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_time_is_up_closes_and_grades() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let deadline = api.deadline(&exam).await;
    let saved = api
        .save(
            exam.caller,
            &exam.id,
            &exam.token,
            &[api.right(&exam, 1, 1)],
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(api.leave(&exam).await.status, 204);
    // Not yet: inside the 15 s the client's own submit may still arrive.
    api.clock.set(deadline + Duration::seconds(14));
    sweeper::run_once(&api.state).await;
    assert_eq!(state_of(&api, &exam).await, "listening");
    api.clock.set(deadline + Duration::seconds(16));
    let report = sweeper::run_once(&api.state).await;
    assert_eq!((report.closed, report.graded, report.failed), (1, 1, 0));
    assert_eq!(state_of(&api, &exam).await, "graded");
    let (reason, submitted_at, flags): (String, OffsetDateTime, Vec<String>) =
        sqlx::query_as("SELECT submit_reason, submitted_at, flags FROM attempts WHERE id = $1")
            .bind(exam.uuid())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(reason, "timeout");
    assert_eq!(submitted_at, deadline);
    assert!(flags.contains(&"TIMED_OUT".to_owned()));
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
    assert_eq!(
        api.outbox_names().await,
        [
            "practice.attempt.submitted.v1",
            "practice.attempt.graded.v1"
        ]
    );
    // Again: nothing more happens.
    let again = sweeper::run_once(&api.state).await;
    assert_eq!((again.closed, again.graded), (0, 0));
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_stale_sound_check_is_closed() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.new_exam(caller).await;
    api.clock.advance(179 * 60);
    sweeper::run_once(&api.state).await;
    assert_eq!(state_of(&api, &exam).await, "sound_check");
    let blocked = api.open_exam_reply(caller).await;
    assert_eq!(blocked.status, 409);
    api.clock.advance(60 + 1);
    let report = sweeper::run_once(&api.state).await;
    assert_eq!(report.failed, 0);
    assert_eq!(state_of(&api, &exam).await, "expired");
    assert!(api.column(&exam, "graded_at").await.is_none());
    assert!(api.column(&exam, "started_at").await.is_none());
    assert!(api.column(&exam, "submitted_at").await.is_none());
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 0);
    assert!(api.outbox_names().await.is_empty());
    // The slot is free again, and a submit of the old one is not allowed.
    let fresh = api.open_exam_reply(caller).await;
    assert_eq!(fresh.status, 201, "{}", fresh.text());
    let submit = api.submit(&exam, "user", &[]).await;
    assert_eq!(submit.status, 409);
}
