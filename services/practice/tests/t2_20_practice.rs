//! Practice (Luyện) mode: create for a section or for question groups, the soft clock, reveal and
//! its freeze, grading, and the retake of everything or of the wrong questions.

#![cfg(test)]

mod support;

use std::sync::Arc;

use practice::clock::sweeper;
use practice::content::ContentError;
use practice::domain::state::State;
use serde_json::{Value, json};
use support::{Api, Caller, answers_body, get, op, post, snapshot_of};
use time::Duration;
use uuid::Uuid;

/// A section whose questions are cut into eight groups of five (Q39 and Q40 are the
/// "either order" pair of the last group).
fn grouped_snapshot(section: Uuid) -> Value {
    let mut snapshot = snapshot_of(section, &[1, 2, 3, 4]);
    let groups: Vec<Value> = (1..=8u32)
        .map(|position| {
            json!({
                "position": position,
                "part": position.div_ceil(2),
                "type": "note_completion",
                "first_question": (position - 1) * 5 + 1,
                "last_question": position * 5,
                "instruction": format!("Group {position}"),
            })
        })
        .collect();
    snapshot["question_groups"] = json!(groups);
    for question in snapshot["questions"].as_array_mut().unwrap() {
        let number = question["number"].as_u64().unwrap();
        question["question_group"] = json!((number - 1) / 5 + 1);
    }
    snapshot
}

fn qid(snapshot: &Value, number: usize) -> String {
    snapshot["questions"][number - 1]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The value that is right for question `number` in `answers_body`.
fn right_value(number: usize) -> Value {
    match number {
        39 => json!(["north"]),
        40 => json!(["south"]),
        n => json!(format!("a{n}")),
    }
}

struct Practice {
    caller: Caller,
    id: String,
    token: String,
    snapshot: Value,
}

impl Practice {
    fn uuid(&self) -> Uuid {
        Uuid::parse_str(&self.id).unwrap()
    }

    fn right(&self, api: &Api, number: usize, seq: i64) -> Value {
        op(
            &qid(&self.snapshot, number),
            seq,
            right_value(number),
            api.now(),
        )
    }

    fn wrong(&self, api: &Api, number: usize, seq: i64) -> Value {
        let value = if number >= 39 {
            json!(["zzz"])
        } else {
            json!("zzz")
        };
        op(&qid(&self.snapshot, number), seq, value, api.now())
    }
}

fn practice_body(section: Uuid, positions: Option<&[u32]>, options: Value) -> Value {
    let target = match positions {
        None => json!({"type": "section", "id": section}),
        Some(positions) => {
            json!({"type": "question_groups", "id": section, "positions": positions})
        }
    };
    json!({"mode": "practice", "target": target, "options": options})
}

async fn create_practice(
    api: &Api,
    caller: Caller,
    snapshot: &Value,
    positions: Option<&[u32]>,
    extra: Value,
) -> support::Reply {
    let section = Uuid::parse_str(snapshot["section_id"].as_str().unwrap()).unwrap();
    api.content.answer(Ok(snapshot.clone()));
    api.content.answer_answers(Ok(answers_body(snapshot)));
    let mut options = json!({"device_name": "Chrome"});
    for (name, value) in extra.as_object().cloned().unwrap_or_default() {
        options[name] = value;
    }
    api.call(
        caller,
        post("/api/v1/attempts")
            .fresh_key()
            .json(&practice_body(section, positions, options)),
    )
    .await
}

async fn open(api: &Api, caller: Caller, positions: Option<&[u32]>, extra: Value) -> Practice {
    let snapshot = grouped_snapshot(Uuid::now_v7());
    let reply = create_practice(api, caller, &snapshot, positions, extra).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    Practice {
        caller,
        id: body["id"].as_str().unwrap().to_owned(),
        token: body["lease_token"].as_str().unwrap().to_owned(),
        snapshot,
    }
}

async fn reveal_with(api: &Api, practice: &Practice, token: &str, scope: Value) -> support::Reply {
    api.call(
        practice.caller,
        post(&format!("/api/v1/attempts/{}/reveal", practice.id))
            .fresh_key()
            .json(&json!({"lease_token": token, "scope": scope})),
    )
    .await
}

async fn reveal(api: &Api, practice: &Practice, scope: Value) -> support::Reply {
    reveal_with(api, practice, &practice.token, scope).await
}

async fn submit(api: &Api, practice: &Practice, reason: &str, ops: &[Value]) -> support::Reply {
    let mut body = json!({"lease_token": practice.token, "reason": reason});
    if !ops.is_empty() {
        body["final_ops"] = json!(ops);
    }
    api.call(
        practice.caller,
        post(&format!("/api/v1/attempts/{}/submit", practice.id)).json(&body),
    )
    .await
}

async fn retake_with(
    api: &Api,
    caller: Caller,
    id: &str,
    scope: &str,
    key: Uuid,
) -> support::Reply {
    api.call(
        caller,
        post(&format!("/api/v1/attempts/{id}/retake"))
            .key(key)
            .json(&json!({"scope": scope, "options": {"device_name": "Safari"}})),
    )
    .await
}

async fn retake(api: &Api, caller: Caller, id: &str, scope: &str) -> support::Reply {
    retake_with(api, caller, id, scope, Uuid::now_v7()).await
}

fn as_practice(body: &Value, caller: Caller, snapshot: &Value) -> Practice {
    Practice {
        caller,
        id: body["id"].as_str().unwrap().to_owned(),
        token: body["lease_token"].as_str().unwrap().to_owned(),
        snapshot: snapshot.clone(),
    }
}

/// Saves and submits the answers; the attempt is graded afterwards.
async fn finish(api: &Api, practice: &Practice, ops: &[Value]) -> Value {
    let reply = submit(api, practice, "user", ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["state"], "graded", "{}", reply.text());
    reply.json()
}

struct Grade {
    raw: i32,
    max: i32,
    band: Option<f64>,
    table: Option<i32>,
    flags: Vec<String>,
}

async fn grade_of(api: &Api, id: Uuid) -> Grade {
    let (raw, max, band, table, flags): (i32, i32, Option<f64>, Option<i32>, Vec<String>) =
        sqlx::query_as(
            "SELECT raw, max, band::float8, band_table_version, flags FROM attempt_grades \
             WHERE attempt_id = $1 ORDER BY grade_version DESC LIMIT 1",
        )
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    Grade {
        raw,
        max,
        band,
        table,
        flags,
    }
}

async fn question_numbers(api: &Api, practice_id: &str, caller: Caller) -> Vec<u64> {
    let content = api.content_of(caller, practice_id).await;
    assert_eq!(content.status, 200, "{}", content.text());
    let mut numbers: Vec<u64> = content.json()["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["number"].as_u64().unwrap())
        .collect();
    numbers.sort_unstable();
    numbers
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_practice_attempt_is_created_for_a_section() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = grouped_snapshot(Uuid::now_v7());
    let reply = create_practice(&api, caller, &snapshot, None, json!({})).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["state"], "practicing");
    assert_eq!(body["mode"], "practice");
    assert_eq!(body["practice"]["reveal"], "after_group");
    assert_eq!(body["practice"]["revealed"], json!([]));
    assert!(body["practice"].get("selection").is_none());
    assert!(body["practice"].get("timer_ms").is_none());
    assert!(body.get("remaining_ms").is_none());
    assert!(body["lease_token"].as_str().unwrap().starts_with("ls_"));
    assert_eq!(body["flags"], json!([]));
    let content = api
        .content_of(caller, body["id"].as_str().unwrap())
        .await
        .text();
    for banned in ["accepted", "\"a1\"", "evidence", "transcript", "north"] {
        assert!(!content.contains(banned), "{banned} in the content");
    }
    let row: (String, Option<String>) =
        sqlx::query_as("SELECT state, started_at::text FROM attempts WHERE id = $1")
            .bind(Uuid::parse_str(body["id"].as_str().unwrap()).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(row.0, "practicing");
    assert!(row.1.is_some());
    let status = api.status_of(caller, body["id"].as_str().unwrap()).await;
    assert_eq!(status.json()["practice"]["reveal"], "after_group");
    let again = api
        .claim(caller, body["id"].as_str().unwrap(), "Safari")
        .await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json()["practice"]["reveal"], "after_group");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_open_exam_does_not_block_practice_and_practice_does_not_block_exam() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.open_exam(caller).await;
    let first = open(&api, caller, None, json!({})).await;
    let second = open(&api, caller, None, json!({})).await;
    assert_ne!(first.id, second.id);
    let blocked = api.open_exam_reply(caller).await;
    assert_eq!(blocked.status, 409, "{}", blocked.text());
    assert_eq!(blocked.code(), "ACTIVE_ATTEMPT_EXISTS");
    assert_eq!(blocked.json()["attempt_id"], exam["id"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_same_key_gives_the_same_practice_attempt() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = grouped_snapshot(Uuid::now_v7());
    api.content.answer(Ok(snapshot.clone()));
    let section: Uuid = snapshot["section_id"].as_str().unwrap().parse().unwrap();
    let key = Uuid::now_v7();
    let body = practice_body(section, None, json!({"device_name": "Chrome"}));
    let one = api
        .call(caller, post("/api/v1/attempts").key(key).json(&body))
        .await;
    let two = api
        .call(caller, post("/api/v1/attempts").key(key).json(&body))
        .await;
    assert_eq!((one.status, two.status), (201, 200));
    assert_eq!(one.json()["id"], two.json()["id"]);
    assert_eq!(one.json()["lease_token"], two.json()["lease_token"]);
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_practice_options_are_checked() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = grouped_snapshot(Uuid::now_v7());
    for (extra, field) in [
        (json!({"timer_ms": 59_999}), "options.timer_ms"),
        (json!({"timer_ms": 14_400_001}), "options.timer_ms"),
        (json!({"timer_ms": "x"}), "options.timer_ms"),
        (json!({"timer_ms": 90_000.5}), "options.timer_ms"),
        (json!({"reveal": "never"}), "options.reveal"),
        (json!({"colour": "red"}), "options.colour"),
    ] {
        let reply = create_practice(&api, caller, &snapshot, None, extra.clone()).await;
        assert_eq!(reply.status, 422, "{extra}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field, "{extra}");
    }
    for (extra, expected) in [
        (json!({"timer_ms": 60_000}), json!(60_000)),
        (json!({"timer_ms": 14_400_000}), json!(14_400_000)),
    ] {
        let reply = create_practice(&api, caller, &snapshot, None, extra).await;
        assert_eq!(reply.status, 201, "{}", reply.text());
        assert_eq!(reply.json()["practice"]["timer_ms"], expected);
    }
    for (name, value) in [("at_end", "at_end"), ("after_question", "after_question")] {
        let reply = create_practice(&api, caller, &snapshot, None, json!({"reveal": value})).await;
        assert_eq!(reply.json()["practice"]["reveal"], name);
    }
    api.content.answer(Ok(snapshot.clone()));
    let section: Uuid = snapshot["section_id"].as_str().unwrap().parse().unwrap();
    for (options, target, field) in [
        (
            json!({"device_name": "a", "timer_ms": 60_000}),
            json!({"type": "section", "id": section}),
            "options.timer_ms",
        ),
        (
            json!({"device_name": "a", "reveal": "at_end"}),
            json!({"type": "section", "id": section}),
            "options.reveal",
        ),
        (
            json!({"device_name": "a"}),
            json!({"type": "question_groups", "id": section, "positions": [1]}),
            "target.type",
        ),
    ] {
        let reply = api
            .call(
                caller,
                post("/api/v1/attempts").fresh_key().json(&json!({
                    "mode": "exam", "target": target, "options": options,
                })),
            )
            .await;
        assert_eq!(reply.status, 422, "{}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field);
        assert_eq!(reply.json()["errors"][0]["code"], "NOT_ALLOWED_IN_EXAM");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r14_groups_filter_the_snapshot_and_keep_numbers() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = grouped_snapshot(Uuid::now_v7());
    let reply = create_practice(&api, caller, &snapshot, Some(&[2, 8]), json!({})).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["flags"], json!(["GROUP_SELECTION"]));
    assert_eq!(
        body["practice"]["selection"],
        json!({"type": "question_groups", "positions": [2, 8]})
    );
    let id = body["id"].as_str().unwrap().to_owned();
    let content = api.content_of(caller, &id).await.json();
    let numbers = question_numbers(&api, &id, caller).await;
    assert_eq!(numbers, [6, 7, 8, 9, 10, 36, 37, 38, 39, 40]);
    let positions: Vec<u64> = content["question_groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["position"].as_u64().unwrap())
        .collect();
    assert_eq!(positions, [2, 8]);
    assert_eq!(content["audio"].as_array().unwrap().len(), 4);
    assert_eq!(content["parts"].as_array().unwrap().len(), 4);
    let attempt = as_practice(&body, caller, &snapshot);
    let ops: Vec<Value> = [6, 7, 8]
        .into_iter()
        .map(|n| attempt.right(&api, n, 1))
        .collect();
    finish(&api, &attempt, &ops).await;
    let grade = grade_of(&api, attempt.uuid()).await;
    assert_eq!((grade.raw, grade.max), (3, 10));
    assert!(grade.flags.contains(&"GROUP_SELECTION".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r14_bad_positions_are_refused() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = grouped_snapshot(Uuid::now_v7());
    let many: Vec<u32> = (1..=51).collect();
    for positions in [
        vec![99],
        vec![1, 1],
        vec![0],
        many,
        Vec::<u32>::new(),
        vec![1, 99],
    ] {
        let reply = create_practice(&api, caller, &snapshot, Some(&positions), json!({})).await;
        assert_eq!(reply.status, 422, "{positions:?}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], "target.positions");
    }
    let plain = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let reply = create_practice(&api, caller, &plain, Some(&[1]), json!({})).await;
    assert_eq!(reply.status, 422, "{}", reply.text());
    assert_eq!(reply.json()["errors"][0]["field"], "target.positions");
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 0);
    assert_eq!(
        api.db.count("SELECT count(*) FROM attempt_snapshots").await,
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r14_no_band_when_groups_are_chosen() {
    let api = Api::new().await;
    let caller = Caller::new();
    let all: Vec<u32> = (1..=8).collect();
    let chosen = open(&api, caller, Some(&all), json!({})).await;
    let ops: Vec<Value> = (1..=40).map(|n| chosen.right(&api, n, 1)).collect();
    finish(&api, &chosen, &ops).await;
    let grade = grade_of(&api, chosen.uuid()).await;
    assert_eq!((grade.raw, grade.max), (40, 40));
    assert_eq!((grade.band, grade.table), (None, None));

    let whole = open(&api, caller, None, json!({})).await;
    let ops: Vec<Value> = (1..=40).map(|n| whole.right(&api, n, 1)).collect();
    finish(&api, &whole, &ops).await;
    let grade = grade_of(&api, whole.uuid()).await;
    assert_eq!(grade.band, Some(9.0));
    assert!(grade.table.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_soft_clock_never_closes() {
    let api = Api::new().await;
    let caller = Caller::new();
    let practice = open(&api, caller, None, json!({"timer_ms": 60_000})).await;
    let status = api.status_of(caller, &practice.id).await.json();
    assert_eq!(status["remaining_ms"], 60_000);
    api.clock.advance(10);
    assert_eq!(
        api.status_of(caller, &practice.id).await.json()["remaining_ms"],
        50_000
    );
    api.clock.advance(600);
    sweeper::run_once(&api.state).await;
    let status = api.status_of(caller, &practice.id).await.json();
    assert_eq!(status["state"], "practicing");
    assert_eq!(status["remaining_ms"], 0);
    api.clock.advance(4 * 3600);
    sweeper::run_once(&api.state).await;
    let status = api.status_of(caller, &practice.id).await.json();
    assert_eq!(status["state"], "practicing");
    assert_eq!(status["practice"]["timer_ms"], 60_000);
    let saved = api
        .save(
            caller,
            &practice.id,
            &practice.token,
            &[practice.right(&api, 1, 1)],
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(saved.json()["applied"].as_array().unwrap().len(), 1);
    let done = submit(&api, &practice, "user", &[]).await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(done.json()["state"], "graded");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_settle_leaves_a_practicing_row_alone() {
    let api = Api::new().await;
    let caller = Caller::new();
    let practice = open(&api, caller, None, json!({})).await;
    api.clock.advance(5 * 3600);
    let before: (String, Option<String>, Option<String>, String) = sqlx::query_as(
        "SELECT state, deadline_at::text, interrupted_at::text, flags::text FROM attempts WHERE id = $1",
    )
    .bind(practice.uuid())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    let mut tx = api.db.pool.begin().await.unwrap();
    let row = practice::store::attempts::lock_by_id(&mut tx, practice.uuid())
        .await
        .unwrap()
        .unwrap();
    assert!(row.deadline_at.is_none());
    let settled = practice::store::clock::settle(&mut tx, &api.state.outbox, row, api.now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(settled.state(), State::Practicing);
    let after: (String, Option<String>, Option<String>, String) = sqlx::query_as(
        "SELECT state, deadline_at::text, interrupted_at::text, flags::text FROM attempts WHERE id = $1",
    )
    .bind(practice.uuid())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(before, after);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM attempt_transitions")
            .await,
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_events_and_heartbeat_on_practice() {
    let api = Api::new().await;
    let caller = Caller::new();
    let practice = open(&api, caller, None, json!({})).await;
    let event = |kind: &str, seq: i64| {
        post(&format!("/api/v1/attempts/{}/events", practice.id)).json(&json!({
            "lease_token": practice.token,
            "type": kind,
            "client_ts": "2026-12-15T10:00:00Z",
            "seq": seq,
        }))
    };
    let hidden = api.call(caller, event("tab_hidden", 1)).await;
    assert_eq!(hidden.status, 200, "{}", hidden.text());
    assert_eq!(hidden.json()["state"], "practicing");
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_events").await, 0);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM attempts WHERE tab_hidden_since IS NOT NULL")
            .await,
        0
    );
    let visible = api.call(caller, event("tab_visible", 2)).await;
    assert_eq!(visible.status, 200);
    for (kind, seq) in [
        ("sound_check_passed", 3),
        ("audio_ready", 4),
        ("exam_started", 5),
        ("audio_ended", 6),
    ] {
        let refused = api.call(caller, event(kind, seq)).await;
        assert_eq!(refused.status, 409, "{kind}: {}", refused.text());
        assert_eq!(refused.code(), "INVALID_TRANSITION");
    }
    let beat = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/heartbeat", practice.id))
                .json(&json!({"lease_token": practice.token, "audio_pos_ms": 5000})),
        )
        .await;
    assert_eq!(beat.status, 200, "{}", beat.text());
    assert_eq!(beat.json()["state"], "practicing");
    assert_eq!(beat.json()["audio_pos_ms"], 5000);
    assert!(beat.json().get("remaining_ms").is_none());
    api.clock.advance(600);
    sweeper::run_once(&api.state).await;
    let status = api.status_of(caller, &practice.id).await.json();
    assert_eq!(status["state"], "practicing");
    assert_eq!(status["audio_pos_ms"], 5000);
    assert_eq!(status["interruptions"]["count"], 0);
    let left = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/leave", practice.id))
                .json(&json!({"lease_token": practice.token})),
        )
        .await;
    assert_eq!(left.status, 204);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_submit_grades_a_practice_attempt() {
    let api = Api::new().await;
    let caller = Caller::new();
    let practice = open(&api, caller, None, json!({})).await;
    let ops: Vec<Value> = (1..=5).map(|n| practice.right(&api, n, 1)).collect();
    let first = submit(&api, &practice, "timeout", &ops).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(first.json()["state"], "graded");
    assert_eq!(first.json()["reason"], "user");
    let reason: Option<String> =
        sqlx::query_scalar("SELECT submit_reason FROM attempts WHERE id = $1")
            .bind(practice.uuid())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("user"));
    let flags: Vec<String> = sqlx::query_scalar("SELECT flags FROM attempts WHERE id = $1")
        .bind(practice.uuid())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert!(flags.is_empty(), "{flags:?}");
    let second = submit(&api, &practice, "user", &[]).await;
    assert_eq!(second.status, 200);
    assert_eq!(second.json()["submitted_at"], first.json()["submitted_at"]);
    assert_eq!(second.json()["state"], "graded");
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE subject = 'practice.attempt.graded.v1'",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(payload["mode"], "practice");
    assert_eq!(payload["raw"], 5);
    let result = api.result_as(caller, &practice.id).await;
    assert_eq!(result.status, 200, "{}", result.text());
    assert_eq!(result.json()["max"], 40);
}

/// Q1 right, Q2 wrong, Q3 right, Q4 right, Q5 blank (group 1).
async fn mixed_group(api: &Api, practice: &Practice) {
    let saved = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            &[
                practice.right(api, 1, 1),
                practice.wrong(api, 2, 1),
                practice.right(api, 3, 1),
                practice.right(api, 4, 1),
            ],
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_reveal_group_tells_correct_and_wrong_only() {
    let api = Api::new().await;
    let practice = open(&api, Caller::new(), None, json!({})).await;
    mixed_group(&api, &practice).await;
    let reply = reveal(&api, &practice, json!({"type": "group", "position": 1})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let told = reply.json()["revealed"].as_array().unwrap().clone();
    let summary: Vec<(u64, bool, Option<bool>)> = told
        .iter()
        .map(|item| {
            (
                item["number"].as_u64().unwrap(),
                item["answered"].as_bool().unwrap(),
                item.get("correct").and_then(Value::as_bool),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (1, true, Some(true)),
            (2, true, Some(false)),
            (3, true, Some(true)),
            (4, true, Some(true)),
            (5, false, None),
        ]
    );
    let text = reply.text();
    for banned in [
        "accepted",
        "evidence",
        "\"a1\"",
        "\"a2\"",
        "zzz",
        "north",
        "transcript",
    ] {
        assert!(!text.contains(banned), "{banned} in {text}");
    }
    assert_eq!(told[0]["question_id"], qid(&practice.snapshot, 1));
    let status = api.status_of(practice.caller, &practice.id).await.json();
    assert_eq!(status["practice"]["revealed"].as_array().unwrap().len(), 4);
    assert_eq!(status["practice"]["revealed"][1]["correct"], false);
    let one = reveal(&api, &practice, json!({"type": "question", "number": 2})).await;
    assert_eq!(one.json()["revealed"].as_array().unwrap().len(), 1);
    let all = reveal(&api, &practice, json!({"type": "all"})).await;
    assert_eq!(all.json()["revealed"].as_array().unwrap().len(), 40);
    assert_eq!(
        api.db.count("SELECT count(*) FROM attempt_reveals").await,
        4
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_reveal_freezes_the_question() {
    let api = Api::new().await;
    let practice = open(&api, Caller::new(), None, json!({})).await;
    mixed_group(&api, &practice).await;
    let told = reveal(&api, &practice, json!({"type": "group", "position": 1})).await;
    assert_eq!(told.status, 200);
    let fix = practice.right(&api, 2, 2);
    let first = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            std::slice::from_ref(&fix),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(first.json()["applied"], json!([]));
    assert_eq!(first.json()["rejected"][0]["reason"], "REVEALED");
    assert_eq!(first.json()["rejected"][0]["op_id"], fix["op_id"]);
    assert_eq!(first.json()["rejected"][0]["current"]["value"], "zzz");
    let again = api
        .save(practice.caller, &practice.id, &practice.token, &[fix])
        .await;
    assert_eq!(again.json()["rejected"], first.json()["rejected"]);
    let blank = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            &[practice.right(&api, 5, 1), practice.right(&api, 6, 1)],
        )
        .await;
    assert_eq!(blank.json()["applied"].as_array().unwrap().len(), 2);
    let after = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            &[practice.right(&api, 1, 5)],
        )
        .await;
    assert_eq!(
        after.json()["rejected"][0]["reason"],
        "REVEALED",
        "Q1 was revealed too"
    );
    finish(&api, &practice, &[]).await;
    let grade = grade_of(&api, practice.uuid()).await;
    assert_eq!(
        grade.raw, 5,
        "Q1, Q3, Q4, Q5, Q6 are right; Q2 stays the first answer"
    );
    let sync = api
        .sync(
            practice.caller,
            &[json!({"attempt_id": practice.id, "ops": [practice.right(&api, 2, 9)]})],
        )
        .await;
    assert!(sync.status == 200 || sync.status == 409, "{}", sync.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_reveal_is_idempotent_and_stable() {
    let api = Api::new().await;
    let practice = open(&api, Caller::new(), None, json!({})).await;
    mixed_group(&api, &practice).await;
    let key = Uuid::now_v7();
    let send = |key: Uuid| {
        api.call(
            practice.caller,
            post(&format!("/api/v1/attempts/{}/reveal", practice.id))
                .key(key)
                .json(&json!({"lease_token": practice.token,
                              "scope": {"type": "group", "position": 1}})),
        )
    };
    let one = send(key).await;
    let two = send(key).await;
    assert_eq!(one.status, 200, "{}", one.text());
    assert_eq!(one.json(), two.json());
    assert_eq!(two.header("Idempotent-Replayed").as_deref(), Some("true"));
    let mut changed = answers_body(&practice.snapshot);
    for item in changed["items"].as_array_mut().unwrap() {
        item["accepted"] = json!(["something else"]);
        item.as_object_mut().unwrap().remove("group");
    }
    api.content.answer_answers(Ok(changed));
    let three = send(Uuid::now_v7()).await;
    assert_eq!(three.status, 200, "{}", three.text());
    assert_eq!(three.json(), one.json());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_reveal_races_with_a_save() {
    let api = Arc::new(Api::new().await);
    let practice = Arc::new(open(&api, Caller::new(), None, json!({})).await);
    let saved = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            &[practice.wrong(&api, 1, 1)],
        )
        .await;
    assert_eq!(saved.status, 200);
    let (reached, release) = api.content.hold_next_answers();
    let task = {
        let (api, practice) = (api.clone(), practice.clone());
        tokio::spawn(async move {
            reveal(&api, &practice, json!({"type": "question", "number": 1})).await
        })
    };
    reached.await.unwrap();
    let late = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            &[practice.right(&api, 1, 2)],
        )
        .await;
    assert_eq!(
        late.json()["applied"].as_array().unwrap().len(),
        1,
        "{}",
        late.text()
    );
    release.send(()).unwrap();
    let reply = task.await.unwrap();
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["revealed"][0]["correct"], true);
    let after = api
        .save(
            practice.caller,
            &practice.id,
            &practice.token,
            &[practice.wrong(&api, 1, 3)],
        )
        .await;
    assert_eq!(after.json()["rejected"][0]["reason"], "REVEALED");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_reveal_refusals() {
    let api = Api::new().await;
    let caller = Caller::new();
    let practice = open(&api, caller, None, json!({})).await;
    mixed_group(&api, &practice).await;
    let group = json!({"type": "group", "position": 1});

    let wrong_token = reveal_with(&api, &practice, "ls_nope", group.clone()).await;
    assert_eq!(
        (wrong_token.status, wrong_token.code().as_str()),
        (409, "ATTEMPT_LEASE_LOST")
    );
    for scope in [
        json!({"type": "question", "number": 99}),
        json!({"type": "group", "position": 99}),
    ] {
        let reply = reveal(&api, &practice, scope).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], "scope");
        assert_eq!(reply.json()["errors"][0]["code"], "UNKNOWN_SCOPE");
    }
    for scope in [
        json!({"type": "nope"}),
        json!({"type": "question"}),
        json!({"type": "group", "position": 0}),
        json!({"type": "all", "number": 1}),
    ] {
        let reply = reveal(&api, &practice, scope).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
    }

    api.content.answer_answers(Err(ContentError::Unavailable));
    let down = reveal(&api, &practice, group.clone()).await;
    assert_eq!(down.status, 503, "{}", down.text());
    assert_eq!(down.header("Retry-After").as_deref(), Some("5"));
    assert_eq!(
        api.db.count("SELECT count(*) FROM attempt_reveals").await,
        0
    );
    api.content
        .answer_answers(Ok(answers_body(&practice.snapshot)));

    let exam = api.started_exam(caller).await;
    let in_exam = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/reveal", exam.id))
                .fresh_key()
                .json(&json!({"lease_token": exam.token, "scope": {"type": "all"}})),
        )
        .await;
    assert_eq!(in_exam.status, 403, "{}", in_exam.text());
    assert_eq!(in_exam.code(), "NOT_IN_EXAM");
    api.content
        .answer_answers(Ok(answers_body(&practice.snapshot)));

    finish(&api, &practice, &[]).await;
    let closed = reveal(&api, &practice, group).await;
    assert_eq!(closed.status, 409, "{}", closed.text());
    assert_eq!(closed.code(), "ALREADY_SUBMITTED");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_user_b_cannot_reveal_or_read_user_a_practice_attempt() {
    let api = Api::new().await;
    let a = Caller::new();
    let b = Caller::new();
    let practice = open(&api, a, None, json!({})).await;
    finish(&api, &practice, &[]).await;
    let unknown = Uuid::now_v7().to_string();
    let body = |token: &str| json!({"lease_token": token, "scope": {"type": "all"}});
    let calls = |id: &str| {
        vec![
            get(&format!("/api/v1/attempts/{id}")),
            get(&format!("/api/v1/attempts/{id}/content")),
            get(&format!("/api/v1/attempts/{id}/result")),
            post(&format!("/api/v1/attempts/{id}/reveal"))
                .fresh_key()
                .json(&body(&practice.token)),
            post(&format!("/api/v1/attempts/{id}/retake"))
                .fresh_key()
                .json(&json!({"scope": "all", "options": {"device_name": "x"}})),
        ]
    };
    let theirs = calls(&practice.id);
    let nobody = calls(&unknown);
    for (mine, other) in theirs.into_iter().zip(nobody) {
        let seen = api.call(b, mine).await;
        let expected = api.call(b, other).await;
        assert_eq!(seen.status, 404, "{}", seen.text());
        assert_eq!(seen.without_trace(), expected.without_trace());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_retake_all_copies_the_snapshot() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = open(&api, caller, Some(&[1, 2]), json!({})).await;
    let ops: Vec<Value> = (1..=4).map(|n| source.right(&api, n, 1)).collect();
    finish(&api, &source, &ops).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let reply = retake(&api, caller, &source.id, "all").await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    assert_ne!(body["id"], json!(source.id));
    assert_eq!(body["state"], "practicing");
    assert_eq!(body["mode"], "practice");
    assert_eq!(body["practice"]["retake_of"], json!(source.id));
    assert_eq!(
        body["practice"]["selection"],
        json!({"type": "question_groups", "positions": [1, 2]})
    );
    assert_eq!(body["flags"], json!(["RETAKE", "GROUP_SELECTION"]));
    assert_ne!(body["lease_token"], json!(source.token));
    assert_eq!(body["version_id"], source.snapshot["version_id"]);
    let new_id = body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        question_numbers(&api, &new_id, caller).await,
        question_numbers(&api, &source.id, caller).await
    );
    let theirs = api.content_of(caller, &new_id).await.json();
    let mine = api.content_of(caller, &source.id).await.json();
    assert_eq!(theirs["questions"], mine["questions"]);
    let status = api.status_of(caller, &source.id).await.json();
    assert_eq!(status["state"], "graded");
    assert_eq!(status["flags"], json!(["GROUP_SELECTION"]));
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
}

/// Saves a graded section attempt: 1..=30 right, 31..=34 wrong, 35 and 36 blank, 37..=40 right.
async fn graded_with_six_wrong(api: &Api, caller: Caller) -> Practice {
    let practice = open(api, caller, None, json!({})).await;
    let mut ops: Vec<Value> = Vec::new();
    for n in (1..=30).chain(37..=40) {
        ops.push(practice.right(api, n, 1));
    }
    for n in 31..=34 {
        ops.push(practice.wrong(api, n, 1));
    }
    finish(api, &practice, &ops).await;
    let grade = grade_of(api, practice.uuid()).await;
    assert_eq!((grade.raw, grade.max), (34, 40));
    practice
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_retake_wrong_only() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = graded_with_six_wrong(&api, caller).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let reply = retake(&api, caller, &source.id, "wrong").await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    let new_id = body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        question_numbers(&api, &new_id, caller).await,
        [31, 32, 33, 34, 35, 36]
    );
    assert_eq!(
        body["practice"]["selection"],
        json!({"type": "retake_wrong", "numbers": [31, 32, 33, 34, 35, 36]})
    );
    assert_eq!(body["flags"], json!(["RETAKE"]));
    let retaken = as_practice(&body, caller, &source.snapshot);
    let ops: Vec<Value> = (31..=36).map(|n| retaken.right(&api, n, 1)).collect();
    finish(&api, &retaken, &ops).await;
    let grade = grade_of(&api, retaken.uuid()).await;
    assert_eq!((grade.raw, grade.max), (6, 6));
    assert_eq!((grade.band, grade.table), (None, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_retake_wrong_keeps_either_order_groups_whole() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = open(&api, caller, None, json!({})).await;
    let mut ops: Vec<Value> = (1..=38).map(|n| source.right(&api, n, 1)).collect();
    ops.push(source.wrong(&api, 39, 1));
    ops.push(source.right(&api, 40, 1));
    finish(&api, &source, &ops).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let reply = retake(&api, caller, &source.id, "wrong").await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let new_id = reply.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(question_numbers(&api, &new_id, caller).await, [39, 40]);
    assert_eq!(
        reply.json()["practice"]["selection"],
        json!({"type": "retake_wrong", "numbers": [39, 40]})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_nothing_to_retake() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = open(&api, caller, None, json!({})).await;
    let ops: Vec<Value> = (1..=40).map(|n| source.right(&api, n, 1)).collect();
    finish(&api, &source, &ops).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let wrong = retake(&api, caller, &source.id, "wrong").await;
    assert_eq!(wrong.status, 422, "{}", wrong.text());
    assert_eq!(wrong.code(), "NOTHING_TO_RETAKE");
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 1);
    let all = retake(&api, caller, &source.id, "all").await;
    assert_eq!(all.status, 201, "{}", all.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_retake_refusals() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = graded_with_six_wrong(&api, caller).await;
    api.content.answer(Ok(source.snapshot.clone()));

    let open_one = open(&api, caller, None, json!({})).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let practicing = retake(&api, caller, &open_one.id, "all").await;
    assert_eq!(
        (practicing.status, practicing.code().as_str()),
        (409, "NOT_GRADED")
    );

    let waiting = open(&api, caller, None, json!({})).await;
    api.content.answer_answers(Err(ContentError::Unavailable));
    let submitted = submit(&api, &waiting, "user", &[]).await;
    assert_eq!(submitted.json()["state"], "submitted");
    api.content.answer(Ok(source.snapshot.clone()));
    let not_graded = retake(&api, caller, &waiting.id, "all").await;
    assert_eq!(
        (not_graded.status, not_graded.code().as_str()),
        (409, "NOT_GRADED")
    );

    let stranger = retake(&api, Caller::new(), &source.id, "all").await;
    assert_eq!(stranger.status, 404);

    api.content.answer(Err(ContentError::Withdrawn));
    let withdrawn = retake(&api, caller, &source.id, "all").await;
    assert_eq!(
        (withdrawn.status, withdrawn.code().as_str()),
        (410, "TEST_WITHDRAWN")
    );
    api.content.answer(Err(ContentError::NotFound));
    assert_eq!(retake(&api, caller, &source.id, "all").await.status, 404);
    api.content.answer(Err(ContentError::Unavailable));
    assert_eq!(retake(&api, caller, &source.id, "all").await.status, 503);

    api.content.answer(Err(ContentError::NotAllowed(vec![
        "MISSING_AUDIO".to_owned(),
    ])));
    let allowed = retake(&api, caller, &source.id, "all").await;
    assert_eq!(allowed.status, 201, "{}", allowed.text());

    api.content.answer(Ok(source.snapshot.clone()));
    let key = Uuid::now_v7();
    let one = retake_with(&api, caller, &source.id, "wrong", key).await;
    let two = retake_with(&api, caller, &source.id, "wrong", key).await;
    assert_eq!((one.status, two.status), (201, 200), "{}", two.text());
    assert_eq!(one.json()["id"], two.json()["id"]);
    assert_eq!(one.json()["lease_token"], two.json()["lease_token"]);

    let bad = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/retake", source.id))
                .fresh_key()
                .json(&json!({"scope": "some", "options": {"device_name": "x"}})),
        )
        .await;
    assert_eq!(bad.status, 422);
    assert_eq!(bad.json()["errors"][0]["field"], "scope");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_retake_flag_reaches_the_graded_event() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = graded_with_six_wrong(&api, caller).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let reply = retake(&api, caller, &source.id, "wrong").await;
    let retaken = as_practice(&reply.json(), caller, &source.snapshot);
    let ops: Vec<Value> = (31..=36).map(|n| retaken.right(&api, n, 1)).collect();
    finish(&api, &retaken, &ops).await;
    let payloads: Vec<Value> = sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE subject = 'practice.attempt.graded.v1' \
         ORDER BY created_at, event_id",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(payloads.len(), 2);
    let first = payloads
        .iter()
        .find(|payload| payload["attempt_id"] == json!(source.id))
        .unwrap();
    assert_eq!(first["flags"], json!([]));
    assert_eq!(first["mode"], "practice");
    let second = payloads
        .iter()
        .find(|payload| payload["attempt_id"] == json!(retaken.id))
        .unwrap();
    assert_eq!(second["flags"], json!(["RETAKE"]));
    assert_eq!(second["mode"], "practice");
    assert_eq!(second["raw"], 6);
    let stored = grade_of(&api, retaken.uuid()).await;
    assert_eq!(stored.flags, ["RETAKE"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_retake_of_a_retake() {
    let api = Api::new().await;
    let caller = Caller::new();
    let source = graded_with_six_wrong(&api, caller).await;
    api.content.answer(Ok(source.snapshot.clone()));
    let first = retake(&api, caller, &source.id, "wrong").await.json();
    let middle = as_practice(&first, caller, &source.snapshot);
    let ops: Vec<Value> = [31, 32, 33]
        .into_iter()
        .map(|n| middle.right(&api, n, 1))
        .collect();
    finish(&api, &middle, &ops).await;
    let second = retake(&api, caller, &middle.id, "wrong").await;
    assert_eq!(second.status, 201, "{}", second.text());
    assert_eq!(second.json()["practice"]["retake_of"], json!(middle.id));
    let new_id = second.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(question_numbers(&api, &new_id, caller).await, [34, 35, 36]);
    let all = retake(&api, caller, &middle.id, "all").await;
    assert_eq!(all.json()["practice"]["retake_of"], json!(middle.id));
}

#[tokio::test(flavor = "multi_thread")]
async fn t2_20_migration_and_old_rows() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.started_exam(caller).await;
    let status = api.status_of(caller, &exam.id).await;
    assert_eq!(status.json()["state"], "listening");
    assert!(status.json().get("practice").is_none());
    let (selection, options, retake_of): (Option<Value>, Option<Value>, Option<Uuid>) =
        sqlx::query_as("SELECT selection, practice_options, retake_of FROM attempts")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!((selection, options, retake_of), (None, None, None));

    let practicing = sqlx::query("UPDATE attempts SET state = 'practicing' WHERE id = $1")
        .bind(exam.uuid())
        .execute(&api.db.pool)
        .await;
    assert!(practicing.is_ok());
    let refused = sqlx::query("UPDATE attempts SET state = 'practice' WHERE id = $1")
        .bind(exam.uuid())
        .execute(&api.db.pool)
        .await;
    assert!(refused.is_err());
    let reveal_check = sqlx::query(
        "INSERT INTO attempt_reveals (attempt_id, question_id, answered, correct, revealed_at) \
         VALUES ($1, $2, false, true, now())",
    )
    .bind(exam.uuid())
    .bind(Uuid::now_v7())
    .execute(&api.db.pool)
    .await;
    assert!(reveal_check.is_err(), "a blank question cannot be correct");

    let services = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let violations = common::db::lint::check_services_folder(&services).unwrap();
    assert!(violations.is_empty(), "{violations:?}");
    let _ = Duration::seconds(0);
}
