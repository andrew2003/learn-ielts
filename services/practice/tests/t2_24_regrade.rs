//! Regrading old attempts after the learner corrected an answer key: the inbox row, the worker,
//! the new grade, the event and the result call.

#![cfg(test)]

mod support;

use std::sync::Arc;

use common::events::{
    Delivery, EventContext, MAX_DELIVERIES, Outcome, UuidV7Generator, handle_delivery,
};
use practice::clock::sweeper;
use practice::content::ContentError;
use practice::events::corrections::{CONSUMER, CORRECTED, Corrections};
use practice::regrade::{self, RegradeReport};
use practice::store::band_tables;
use serde::Deserialize;
use serde_json::{Value, json};
use support::{Api, Caller, answers_body, op, post, snapshot_of};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const MINE: &str = "mymine";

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

fn qid(snapshot: &Value, number: usize) -> Uuid {
    Uuid::parse_str(snapshot["questions"][number - 1]["id"].as_str().unwrap()).unwrap()
}

fn section_id_of(snapshot: &Value) -> Uuid {
    Uuid::parse_str(snapshot["section_id"].as_str().unwrap()).unwrap()
}

fn version_of(snapshot: &Value) -> Uuid {
    Uuid::parse_str(snapshot["version_id"].as_str().unwrap()).unwrap()
}

fn right_value(number: usize) -> Value {
    match number {
        39 => json!(["north"]),
        40 => json!(["south"]),
        n => json!(format!("a{n}")),
    }
}

/// The keys of `content` with one more accepted answer for question `number`.
fn keys_with(snapshot: &Value, number: usize, extra: &str) -> Value {
    let mut keys = answers_body(snapshot);
    let accepted = keys["items"][number - 1]["accepted"]
        .as_array_mut()
        .unwrap();
    accepted.push(json!(extra));
    keys
}

fn keys_without(snapshot: &Value, number: usize) -> Value {
    let mut keys = answers_body(snapshot);
    keys["items"].as_array_mut().unwrap().remove(number - 1);
    keys
}

fn context(api: &Api) -> EventContext {
    EventContext {
        clock: api.clock.clone(),
        ids: Arc::new(UuidV7Generator),
    }
}

fn correction_payload(user: Uuid, snapshot: &Value, number: usize, correction: Uuid) -> Value {
    json!({
        "correction_id": correction,
        "question_id": qid(snapshot, number),
        "version": 1,
        "version_id": version_of(snapshot),
        "scope": "user",
        "user_id": user,
    })
}

fn delivery(event_id: Uuid, user: Option<Uuid>, payload: &Value, count: i64) -> Delivery {
    let at = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let mut headers = vec![
        ("event-id".to_owned(), event_id.to_string()),
        ("occurred-at".to_owned(), at),
        ("schema-version".to_owned(), "1".to_owned()),
        ("trace-id".to_owned(), "trace-1".to_owned()),
    ];
    if let Some(user) = user {
        headers.push(("user-id".to_owned(), user.to_string()));
    }
    Delivery {
        subject: CORRECTED.to_owned(),
        headers,
        payload: payload.to_string().into_bytes(),
        delivery_count: count,
    }
}

async fn feed(api: &Api, message: &Delivery) -> Outcome {
    let handler = Corrections::new(api.clock.clone());
    handle_delivery(&api.db.pool, CONSUMER, message, &handler, &context(api))
        .await
        .unwrap()
}

/// The event content sends when `user` corrected question `number` for themselves.
async fn corrected(api: &Api, user: Uuid, snapshot: &Value, number: usize) -> Uuid {
    let correction = Uuid::now_v7();
    let payload = correction_payload(user, snapshot, number, correction);
    let outcome = feed(api, &delivery(Uuid::now_v7(), Some(user), &payload, 1)).await;
    assert_eq!(outcome, Outcome::Processed);
    correction
}

struct Made {
    id: Uuid,
    token: String,
}

async fn create(api: &Api, caller: Caller, snapshot: &Value, positions: Option<&[u32]>) -> Made {
    let section = Uuid::parse_str(snapshot["section_id"].as_str().unwrap()).unwrap();
    api.content.answer(Ok(snapshot.clone()));
    let target = match positions {
        None => json!({"type": "section", "id": section}),
        Some(positions) => {
            json!({"type": "question_groups", "id": section, "positions": positions})
        }
    };
    let reply = api
        .call(
            caller,
            post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": "practice",
                "target": target,
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    Made {
        id: Uuid::parse_str(body["id"].as_str().unwrap()).unwrap(),
        token: body["lease_token"].as_str().unwrap().to_owned(),
    }
}

async fn submit(api: &Api, caller: Caller, made: &Made, ops: &[Value]) -> Value {
    let reply = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/submit", made.id)).json(&json!({
                "lease_token": made.token, "reason": "user", "final_ops": ops,
            })),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// Right answers for `numbers`, except that question 30 (when asked) is answered `MINE`.
fn ops_for(api: &Api, snapshot: &Value, numbers: &[usize], mine: &[usize]) -> Vec<Value> {
    numbers
        .iter()
        .map(|&n| {
            let value = if mine.contains(&n) {
                json!(MINE)
            } else {
                right_value(n)
            };
            op(&qid(snapshot, n).to_string(), 1, value, api.now())
        })
        .collect()
}

/// A graded attempt on a whole section, questions 1 to 29 right, 30 answered `MINE`, 31-40 empty:
/// 29 of 40 under the keys of `answers_body`.
async fn graded_whole(api: &Api, caller: Caller, snapshot: &Value) -> Uuid {
    api.content.answer_answers(Ok(answers_body(snapshot)));
    let made = create(api, caller, snapshot, None).await;
    let numbers: Vec<usize> = (1..=30).collect();
    let ops = ops_for(api, snapshot, &numbers, &[30]);
    let body = submit(api, caller, &made, &ops).await;
    assert_eq!(body["state"], "graded", "{body}");
    made.id
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct Line {
    version: i32,
    raw: i32,
    max: i32,
    band: Option<f64>,
    table: Option<i32>,
    flags: Vec<String>,
    correction: Option<Uuid>,
}

async fn lines(api: &Api, attempt: Uuid) -> Vec<Line> {
    sqlx::query_as(
        "SELECT grade_version AS version, raw, max, band::float8 AS band, \
         band_table_version AS \"table\", flags, correction_id AS correction \
         FROM attempt_grades WHERE attempt_id = $1 ORDER BY grade_version",
    )
    .bind(attempt)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn grade_row(api: &Api, attempt: Uuid, version: i32) -> Value {
    sqlx::query_scalar(
        "SELECT to_jsonb(g) FROM attempt_grades g WHERE attempt_id = $1 AND grade_version = $2",
    )
    .bind(attempt)
    .bind(version)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

async fn regraded_events(api: &Api) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE subject = 'practice.attempt.regraded.v1' \
         ORDER BY created_at, event_id",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn request_state(api: &Api, correction: Uuid) -> (String, Option<String>, i32) {
    sqlx::query_as("SELECT state, code, attempts FROM regrade_requests WHERE correction_id = $1")
        .bind(correction)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn retry_at(api: &Api, correction: Uuid) -> OffsetDateTime {
    sqlx::query_scalar("SELECT retry_at FROM regrade_requests WHERE correction_id = $1")
        .bind(correction)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

fn same_time(left: OffsetDateTime, right: OffsetDateTime) -> bool {
    (left - right).abs() < Duration::milliseconds(1)
}

async fn run(api: &Api) -> RegradeReport {
    regrade::run_once(&api.state).await
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_correction_that_flips_a_mark_adds_a_grade() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    let first = lines(&api, attempt).await;
    assert_eq!((first[0].raw, first[0].max, first[0].version), (29, 40, 1));
    let graded_before = api
        .db
        .count("SELECT count(*) FROM outbox_events WHERE subject = 'practice.attempt.graded.v1'")
        .await;

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let correction = corrected(&api, caller.user_id, &snapshot, 30).await;
    let report = run(&api).await;
    assert_eq!(
        report,
        RegradeReport {
            requests: 1,
            regraded: 1,
            ..RegradeReport::default()
        }
    );

    let all = lines(&api, attempt).await;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0], first[0]);
    assert_eq!(all[1].version, 2);
    assert_eq!((all[1].raw, all[1].max), (30, 40));
    assert_eq!(all[1].correction, Some(correction));
    assert_eq!(request_state(&api, correction).await.0, "done");

    let events = regraded_events(&api).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["correction_id"], json!(correction));
    assert_eq!(events[0]["grade_version"], 2);
    assert_eq!(events[0]["raw"], 30);
    let wrong: Vec<String> = events[0]["wrong_question_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    assert!(!wrong.contains(&qid(&snapshot, 30).to_string()));
    assert!(wrong.contains(&qid(&snapshot, 31).to_string()));
    assert_eq!(wrong.len(), 10);
    let graded_after = api
        .db
        .count("SELECT count(*) FROM outbox_events WHERE subject = 'practice.attempt.graded.v1'")
        .await;
    assert_eq!(graded_before, graded_after, "no new graded event");
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_old_grade_is_kept_byte_for_byte() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    let before = grade_row(&api, attempt, 1).await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    corrected(&api, caller.user_id, &snapshot, 30).await;
    assert_eq!(run(&api).await.regraded, 1);
    assert_eq!(grade_row(&api, attempt, 1).await, before);
    assert_eq!(before["correction_id"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_running_again_does_not_double() {
    let api = Arc::new(Api::new().await);
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));

    let correction = Uuid::now_v7();
    let payload = correction_payload(caller.user_id, &snapshot, 30, correction);
    let same = delivery(Uuid::now_v7(), Some(caller.user_id), &payload, 1);
    assert_eq!(feed(&api, &same).await, Outcome::Processed);
    assert_eq!(feed(&api, &same).await, Outcome::Duplicate);
    let renamed = delivery(Uuid::now_v7(), Some(caller.user_id), &payload, 1);
    assert_eq!(feed(&api, &renamed).await, Outcome::Processed);
    assert_eq!(
        api.db.count("SELECT count(*) FROM regrade_requests").await,
        1
    );

    let (one, two) = {
        let (a, b) = (api.clone(), api.clone());
        let one = tokio::spawn(async move { regrade::run_once(&a.state).await });
        let two = tokio::spawn(async move { regrade::run_once(&b.state).await });
        (one.await.unwrap(), two.await.unwrap())
    };
    assert_eq!(one.regraded + two.regraded, 1, "{one:?} {two:?}");
    for _ in 0..3 {
        run(&api).await;
    }
    assert_eq!(lines(&api, attempt).await.len(), 2);
    assert_eq!(regraded_events(&api).await.len(), 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM attempt_regrades").await,
        1
    );

    // Concurrent runs for two attempts of the same learner: still one grade each.
    let second = graded_whole(&api, caller, &snapshot).await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let again = corrected(&api, caller.user_id, &snapshot, 30).await;
    let (one, two) = {
        let (a, b) = (api.clone(), api.clone());
        let one = tokio::spawn(async move { regrade::run_once(&a.state).await });
        let two = tokio::spawn(async move { regrade::run_once(&b.state).await });
        (one.await.unwrap(), two.await.unwrap())
    };
    assert_eq!(one.regraded + two.regraded, 1, "{one:?} {two:?}");
    assert_eq!(lines(&api, second).await.len(), 2);
    assert_eq!(lines(&api, attempt).await.len(), 2);
    assert_eq!(request_state(&api, again).await.0, "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_unchanged_marks_write_nothing() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    let events_before = api.db.count("SELECT count(*) FROM outbox_events").await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 5, "other")));
    let correction = corrected(&api, caller.user_id, &snapshot, 5).await;
    let report = run(&api).await;
    assert_eq!(report.unchanged, 1);
    assert_eq!(report.regraded, 0);
    assert_eq!(lines(&api, attempt).await.len(), 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM outbox_events").await,
        events_before
    );
    let outcome: String = sqlx::query_scalar(
        "SELECT outcome FROM attempt_regrades WHERE attempt_id = $1 AND correction_id = $2",
    )
    .bind(attempt)
    .bind(correction)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(outcome, "unchanged");
    assert_eq!(request_state(&api, correction).await.0, "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_only_the_learner_who_corrected_is_regraded() {
    let api = Api::new().await;
    let (a, b) = (Caller::new(), Caller::new());
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let mine = graded_whole(&api, a, &snapshot).await;
    let theirs = graded_whole(&api, b, &snapshot).await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    corrected(&api, a.user_id, &snapshot, 30).await;
    assert_eq!(run(&api).await.regraded, 1);
    assert_eq!(lines(&api, mine).await.len(), 2);
    assert_eq!(lines(&api, theirs).await.len(), 1);
    let events = regraded_events(&api).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["user_id"], json!(a.user_id));
    let asked = api.content.answers_asked();
    assert!(
        asked
            .iter()
            .rev()
            .take(1)
            .all(|(user, _)| *user == a.user_id),
        "content was asked for the learner who corrected"
    );
    let theirs_user: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM outbox_events WHERE subject = 'practice.attempt.regraded.v1'",
    )
    .fetch_optional(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(theirs_user, Some(a.user_id));
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_other_versions_and_other_questions_are_left_alone() {
    let api = Api::new().await;
    let caller = Caller::new();
    let old = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let older = graded_whole(&api, caller, &old).await;
    let snapshot = grouped_snapshot(Uuid::now_v7());
    let whole = graded_whole(&api, caller, &snapshot).await;
    // The same version, but a selection that does not hold question 30.
    api.content.answer_answers(Ok(answers_body(&snapshot)));
    let part = create(&api, caller, &snapshot, Some(&[1])).await;
    let numbers: Vec<usize> = (1..=5).collect();
    let ops = ops_for(&api, &snapshot, &numbers, &[]);
    assert_eq!(submit(&api, caller, &part, &ops).await["state"], "graded");

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    corrected(&api, caller.user_id, &snapshot, 30).await;
    let report = run(&api).await;
    assert_eq!(report.regraded, 1);
    assert_eq!(lines(&api, whole).await.len(), 2);
    assert_eq!(lines(&api, older).await.len(), 1);
    assert_eq!(lines(&api, part.id).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_practice_retake_and_group_attempts_are_regraded() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = grouped_snapshot(Uuid::now_v7());
    let source = graded_whole(&api, caller, &snapshot).await;

    api.content.answer(Ok(snapshot.clone()));
    let retake = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{source}/retake"))
                .fresh_key()
                .json(&json!({"scope": "wrong", "options": {"device_name": "Safari"}})),
        )
        .await;
    assert_eq!(retake.status, 201, "{}", retake.text());
    let retake_id = Uuid::parse_str(retake.json()["id"].as_str().unwrap()).unwrap();
    let retake_made = Made {
        id: retake_id,
        token: retake.json()["lease_token"].as_str().unwrap().to_owned(),
    };
    let numbers: Vec<usize> = (30..=30).collect();
    let ops = ops_for(&api, &snapshot, &numbers, &[30]);
    assert_eq!(
        submit(&api, caller, &retake_made, &ops).await["state"],
        "graded"
    );

    api.content.answer_answers(Ok(answers_body(&snapshot)));
    let group = create(&api, caller, &snapshot, Some(&[6])).await;
    let numbers: Vec<usize> = (26..=30).collect();
    let ops = ops_for(&api, &snapshot, &numbers, &[30]);
    assert_eq!(submit(&api, caller, &group, &ops).await["state"], "graded");
    let before = lines(&api, group.id).await;
    assert_eq!((before[0].raw, before[0].max, before[0].band), (4, 5, None));

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    corrected(&api, caller.user_id, &snapshot, 30).await;
    assert_eq!(run(&api).await.regraded, 3);

    let grouped = lines(&api, group.id).await;
    assert_eq!(grouped.len(), 2);
    assert_eq!(
        (grouped[1].raw, grouped[1].max, grouped[1].band),
        (5, 5, None)
    );
    assert!(grouped[1].flags.contains(&"GROUP_SELECTION".to_owned()));
    let retaken = lines(&api, retake_id).await;
    assert_eq!(retaken.len(), 2);
    assert!(retaken[1].flags.contains(&"RETAKE".to_owned()));
    assert_eq!(retaken[1].band, None);
    assert_eq!(lines(&api, source).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_band_uses_the_old_table_version() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    let first = lines(&api, attempt).await;
    assert_eq!((first[0].band, first[0].table), (Some(6.5), Some(1)));

    band_tables::insert_version(
        &api.db.pool,
        "listening",
        &json!([{"band": 9.0, "min_raw": 30, "max_raw": 40},
                {"band": 4.0, "min_raw": 11, "max_raw": 29}]),
        "later table",
        true,
        None,
        api.now(),
    )
    .await
    .unwrap();
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    corrected(&api, caller.user_id, &snapshot, 30).await;
    assert_eq!(run(&api).await.regraded, 1);
    let all = lines(&api, attempt).await;
    assert_eq!(
        (all[1].raw, all[1].band, all[1].table),
        (30, Some(7.0), Some(1))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_incomplete_test_can_become_complete() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    api.content.answer_answers(Ok(keys_without(&snapshot, 30)));
    let made = create(&api, caller, &snapshot, None).await;
    let numbers: Vec<usize> = (1..=30).collect();
    let ops = ops_for(&api, &snapshot, &numbers, &[30]);
    assert_eq!(submit(&api, caller, &made, &ops).await["state"], "graded");
    let first = lines(&api, made.id).await;
    assert!(first[0].flags.contains(&"INCOMPLETE_TEST".to_owned()));
    assert_eq!(
        (first[0].max, first[0].band, first[0].table),
        (39, None, None)
    );

    // A later table is the active one; a grade with no table version uses it.
    band_tables::insert_version(
        &api.db.pool,
        "listening",
        &json!([{"band": 8.0, "min_raw": 30, "max_raw": 40},
                {"band": 4.0, "min_raw": 11, "max_raw": 29}]),
        "later table",
        true,
        None,
        api.now(),
    )
    .await
    .unwrap();
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    corrected(&api, caller.user_id, &snapshot, 30).await;
    assert_eq!(run(&api).await.regraded, 1);
    let all = lines(&api, made.id).await;
    assert!(!all[1].flags.contains(&"INCOMPLETE_TEST".to_owned()));
    assert_eq!(
        (all[1].raw, all[1].max, all[1].band, all[1].table),
        (30, 40, Some(8.0), Some(2))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_waits_for_an_attempt_that_is_not_graded_yet() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let done = graded_whole(&api, caller, &snapshot).await;

    // A second attempt is submitted while content cannot give the keys: it waits for its grade.
    api.content.answer_answers(Err(ContentError::Unavailable));
    let waiting = create(&api, caller, &snapshot, None).await;
    let numbers: Vec<usize> = (1..=30).collect();
    let ops = ops_for(&api, &snapshot, &numbers, &[30]);
    let reply = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{}/submit", waiting.id)).json(&json!({
                "lease_token": waiting.token, "reason": "user", "final_ops": ops,
            })),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["state"], "submitted");

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let correction = corrected(&api, caller.user_id, &snapshot, 30).await;
    let now = api.now();
    let report = run(&api).await;
    assert_eq!(report.waiting, 1);
    assert_eq!(report.regraded, 0);
    assert_eq!(request_state(&api, correction).await.0, "pending");
    assert!(same_time(
        retry_at(&api, correction).await,
        now + Duration::seconds(30)
    ));
    assert_eq!(lines(&api, done).await.len(), 1);

    // The waiting attempt is graded with the keys content gave before the correction.
    api.content.answer_answers(Ok(answers_body(&snapshot)));
    api.clock.advance(31);
    let swept = sweeper::run_once(&api.state).await;
    assert_eq!(swept.graded, 1);
    assert_eq!(lines(&api, waiting.id).await[0].raw, 29);

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let report = run(&api).await;
    assert_eq!(report.regraded, 2, "{report:?}");
    assert_eq!(lines(&api, waiting.id).await.len(), 2);
    assert_eq!(lines(&api, done).await.len(), 2);
    assert_eq!(request_state(&api, correction).await.0, "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_content_down_keeps_the_request() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;

    api.content.answer_answers(Err(ContentError::Unavailable));
    let correction = corrected(&api, caller.user_id, &snapshot, 30).await;
    let now = api.now();
    let report = run(&api).await;
    assert_eq!((report.requests, report.failed), (1, 1));
    assert_eq!(
        request_state(&api, correction).await,
        ("pending".to_owned(), None, 1)
    );
    assert!(same_time(
        retry_at(&api, correction).await,
        now + Duration::seconds(30)
    ));
    assert_eq!(lines(&api, attempt).await.len(), 1);
    assert_eq!(run(&api).await.requests, 0, "not due yet");

    api.clock.advance(31);
    run(&api).await;
    assert_eq!(request_state(&api, correction).await.2, 2);
    assert!(same_time(
        retry_at(&api, correction).await,
        api.now() + Duration::seconds(60)
    ));

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    api.clock.advance(61);
    assert_eq!(run(&api).await.regraded, 1);
    assert_eq!(request_state(&api, correction).await.0, "done");

    // After 20 failures the request is given up and stays in the table.
    api.content.answer_answers(Err(ContentError::Unavailable));
    let hopeless = corrected(&api, caller.user_id, &snapshot, 5).await;
    for _ in 0..25 {
        api.clock.advance(11 * 60);
        run(&api).await;
    }
    assert_eq!(
        request_state(&api, hopeless).await,
        (
            "failed".to_owned(),
            Some("CONTENT_UNAVAILABLE".to_owned()),
            20
        )
    );
    assert_eq!(run(&api).await.requests, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_partial_progress_is_kept() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let first = graded_whole(&api, caller, &snapshot).await;
    let second = graded_whole(&api, caller, &snapshot).await;
    let third = graded_whole(&api, caller, &snapshot).await;

    sqlx::query("CREATE TABLE refused_attempts (attempt_id uuid PRIMARY KEY)")
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO refused_attempts (attempt_id) VALUES ($1)")
        .bind(second)
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE FUNCTION refuse_second_grade() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
           IF NEW.grade_version = 2 \
              AND EXISTS (SELECT 1 FROM refused_attempts WHERE attempt_id = NEW.attempt_id) THEN \
             RAISE EXCEPTION 'refused on purpose'; \
           END IF; \
           RETURN NEW; \
         END $$",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse_second_grade BEFORE INSERT ON attempt_grades \
         FOR EACH ROW EXECUTE FUNCTION refuse_second_grade()",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let correction = corrected(&api, caller.user_id, &snapshot, 30).await;
    let report = run(&api).await;
    assert_eq!((report.regraded, report.failed), (2, 1), "{report:?}");
    assert_eq!(lines(&api, first).await.len(), 2);
    assert_eq!(lines(&api, second).await.len(), 1);
    assert_eq!(lines(&api, third).await.len(), 2);
    assert_eq!(
        request_state(&api, correction).await,
        ("pending".to_owned(), None, 1)
    );
    assert_eq!(
        regraded_events(&api).await.len(),
        2,
        "nothing left of the failed one"
    );

    sqlx::query("DROP TRIGGER refuse_second_grade ON attempt_grades")
        .execute(&api.db.pool)
        .await
        .unwrap();
    api.clock.advance(31);
    let report = run(&api).await;
    assert_eq!((report.regraded, report.failed), (1, 0), "{report:?}");
    for attempt in [first, second, third] {
        assert_eq!(lines(&api, attempt).await.len(), 2);
    }
    assert_eq!(regraded_events(&api).await.len(), 3);
    assert_eq!(request_state(&api, correction).await.0, "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_scope_all_is_ignored() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let correction = Uuid::now_v7();
    let mut payload = correction_payload(caller.user_id, &snapshot, 30, correction);
    payload["scope"] = json!("all");
    let outcome = feed(
        &api,
        &delivery(Uuid::now_v7(), Some(caller.user_id), &payload, 1),
    )
    .await;
    assert_eq!(outcome, Outcome::Processed);
    assert_eq!(
        request_state(&api, correction).await,
        (
            "ignored".to_owned(),
            Some("SCOPE_NOT_SUPPORTED".to_owned()),
            0
        )
    );
    assert_eq!(run(&api).await.requests, 0);
    assert_eq!(lines(&api, attempt).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_bad_event_goes_to_dead_letters() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let mut payload = correction_payload(user, &snapshot, 30, Uuid::now_v7());
    payload["correction_id"] = json!("not-a-uuid");
    let message = delivery(Uuid::now_v7(), Some(user), &payload, MAX_DELIVERIES);
    assert_eq!(feed(&api, &message).await, Outcome::DeadLettered);
    assert_eq!(
        api.db.count("SELECT count(*) FROM regrade_requests").await,
        0
    );
    assert_eq!(api.db.count("SELECT count(*) FROM dead_letters").await, 1);

    let good = correction_payload(user, &snapshot, 30, Uuid::now_v7());
    let other = delivery(Uuid::now_v7(), Some(Uuid::now_v7()), &good, MAX_DELIVERIES);
    assert_eq!(
        feed(&api, &other).await,
        Outcome::DeadLettered,
        "header and body disagree"
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM regrade_requests").await,
        0
    );
}

/// The reader of `learning` (`services/learning/src/events/graded.rs`), copied as a closed shape.
#[derive(Debug, Deserialize)]
struct LearningPayload {
    attempt_id: Uuid,
    user_id: Uuid,
    section_ids: Vec<Uuid>,
    grade_version: i32,
    #[serde(default)]
    correction_id: Option<Uuid>,
    skill: String,
    mode: String,
    raw: i32,
    #[serde(default)]
    band: Option<f64>,
    #[serde(default)]
    flags: Vec<String>,
    #[serde(default)]
    wrong_question_ids: Vec<Uuid>,
}

/// The event with every UUID string blanked, so that a short answer such as `a30` is not found
/// by chance inside the hex digits of a random id.
fn without_uuids(value: &Value) -> Value {
    match value {
        Value::String(text) if Uuid::parse_str(text).is_ok() => json!("<uuid>"),
        Value::Array(items) => Value::Array(items.iter().map(without_uuids).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, field)| (name.clone(), without_uuids(field)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r14_regraded_event_passes_the_learning_reader() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    let mut keys = keys_with(&snapshot, 30, MINE);
    keys["items"][29]["accepted"]
        .as_array_mut()
        .unwrap()
        .push(json!("secretkey77"));
    api.content.answer_answers(Ok(keys));
    corrected(&api, caller.user_id, &snapshot, 30).await;
    run(&api).await;
    let events = regraded_events(&api).await;
    assert_eq!(events.len(), 1);
    let read: LearningPayload = serde_json::from_value(events[0].clone()).unwrap();
    assert!(read.grade_version >= 1 && read.raw >= 0);
    assert!(read.correction_id.is_some());
    assert_eq!(read.section_ids, [section_id_of(&snapshot)]);
    assert_eq!(read.attempt_id, attempt);
    assert_eq!(read.user_id, caller.user_id);
    assert_eq!(
        (read.skill.as_str(), read.mode.as_str()),
        ("listening", "practice")
    );
    assert!(read.band.is_some_and(|band| (0.0..=9.0).contains(&band)));
    for flag in &read.flags {
        assert!(flag.starts_with(|c: char| c.is_ascii_uppercase()));
        assert!(
            flag.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        );
    }
    assert_eq!(read.wrong_question_ids.len(), 10);
    let planted = without_uuids(&json!({"given": "a30", "id": Uuid::now_v7()})).to_string();
    assert!(planted.contains("a30") && planted.contains("<uuid>"));
    let text = without_uuids(&events[0]).to_string();
    for secret in [MINE, "secretkey77", "a30", "a5\""] {
        assert!(!text.contains(secret), "the event holds {secret}");
    }
    let mut names: Vec<&String> = events[0].as_object().unwrap().keys().collect();
    names.sort();
    assert_eq!(
        names,
        [
            "attempt_id",
            "band",
            "correction_id",
            "flags",
            "grade_version",
            "mode",
            "raw",
            "section_ids",
            "skill",
            "user_id",
            "wrong_question_ids"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r14_correction_id_travels() {
    let api = Api::new().await;
    let caller = Caller::new();
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let correction = corrected(&api, caller.user_id, &snapshot, 30).await;
    run(&api).await;
    let request: Uuid = sqlx::query_scalar("SELECT correction_id FROM regrade_requests")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let grade = lines(&api, attempt).await[1].correction;
    let event = regraded_events(&api).await[0]["correction_id"].clone();
    let result = api.result_as(caller, &attempt.to_string()).await;
    assert_eq!(result.status, 200, "{}", result.text());
    let shown = result.json()["regrade"]["correction_id"].clone();
    for found in [json!(request), json!(grade), event, shown] {
        assert_eq!(found, json!(correction));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_result_says_the_score_changed() {
    let api = Api::new().await;
    let (caller, other) = (Caller::new(), Caller::new());
    let snapshot = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let attempt = graded_whole(&api, caller, &snapshot).await;
    let before = api.result_as(caller, &attempt.to_string()).await;
    assert_eq!(before.status, 200);
    assert!(before.json().get("regrade").is_none());
    assert_eq!(before.json()["grade_version"], 1);

    api.content
        .answer_answers(Ok(keys_with(&snapshot, 30, MINE)));
    let correction = corrected(&api, caller.user_id, &snapshot, 30).await;
    run(&api).await;
    let reply = api.result_as(caller, &attempt.to_string()).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        reply.header("cache-control").as_deref(),
        Some("private, no-store")
    );
    let body = reply.json();
    assert_eq!(body["grade_version"], 2);
    assert_eq!(body["raw"], 30);
    assert_eq!(body["regrade"]["correction_id"], json!(correction));
    assert_eq!(
        body["regrade"]["previous"],
        json!({"grade_version": 1, "raw": 29, "max": 40, "band": 6.5})
    );
    let at = body["regrade"]["regraded_at"].as_str().unwrap();
    assert!(OffsetDateTime::parse(at, &Rfc3339).is_ok());
    let found = api.result_as(other, &attempt.to_string()).await;
    assert_eq!(found.status, 404);
}
