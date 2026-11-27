//! Submit, grading, band tables and the events a grade writes.

#![cfg(test)]

mod support;

use std::sync::Arc;

use practice::clock::sweeper;
use practice::content::ContentError;
use practice::domain::band;
use practice::store::band_tables::{self, InsertError};
use serde_json::{Value, json};
use support::{Api, Caller, Exam, op};
use time::Duration;

/// `count` right answers, questions 1 to `count`, as final operations.
fn right_answers(api: &Api, exam: &Exam, count: usize) -> Vec<Value> {
    (1..=count).map(|n| api.right(exam, n, 1)).collect()
}

struct Grade {
    raw: i32,
    max: i32,
    band: Option<f64>,
    table: Option<i32>,
    note: Option<String>,
    flags: Vec<String>,
}

async fn grade_of(api: &Api, exam: &Exam) -> Grade {
    let (raw, max, band, table, note, flags): (
        i32,
        i32,
        Option<f64>,
        Option<i32>,
        Option<String>,
        Vec<String>,
    ) = sqlx::query_as(
        "SELECT raw, max, band::float8, band_table_version, band_note, flags \
         FROM attempt_grades WHERE attempt_id = $1",
    )
    .bind(exam.uuid())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    Grade {
        raw,
        max,
        band,
        table,
        note,
        flags,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_submit_twice_one_result() {
    let api = Arc::new(Api::new().await);
    let exam = api.started_exam(Caller::new()).await;
    let ops = right_answers(&api, &exam, 5);
    let (first, second) = {
        let (a, b) = (api.clone(), api.clone());
        let (e1, e2) = (exam.clone(), exam.clone());
        let ops = Arc::new(ops);
        let (o1, o2) = (ops.clone(), ops);
        let one = tokio::spawn(async move { a.submit(&e1, "user", &o1).await });
        let two = tokio::spawn(async move { b.submit(&e2, "user", &o2).await });
        (one.await.unwrap(), two.await.unwrap())
    };
    assert_eq!(
        (first.status, second.status),
        (200, 200),
        "{}",
        second.text()
    );
    assert_eq!(first.json()["submitted_at"], second.json()["submitted_at"]);
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
    assert_eq!(
        api.outbox_names().await,
        [
            "practice.attempt.submitted.v1",
            "practice.attempt.graded.v1"
        ]
    );
    let third = api.submit(&exam, "user", &[]).await;
    assert_eq!(third.status, 200);
    assert_eq!(third.json()["state"], "graded");
    assert_eq!(third.json()["reason"], "user");
    assert_eq!(third.json()["submitted_at"], first.json()["submitted_at"]);
    // Whatever the token, a repeat answers the same.
    let other = Exam {
        token: "ls_whatever".to_owned(),
        ..exam.clone()
    };
    let fourth = api.submit(&other, "user", &[]).await;
    assert_eq!(fourth.status, 200);
    assert_eq!(fourth.json(), third.json());
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_client_timeout_submit_wins_inside_grace() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let deadline = api.deadline(&exam).await;
    assert_eq!(api.leave(&exam).await.status, 204);
    api.clock.set(deadline + Duration::seconds(2));
    let ops = right_answers(&api, &exam, 3);
    let reply = api.submit(&exam, "timeout", &ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["reason"], "timeout");
    assert_eq!(reply.json()["state"], "graded");
    assert_eq!(grade_of(&api, &exam).await.raw, 3);
    let flags: Vec<String> = sqlx::query_scalar("SELECT flags FROM attempts WHERE id = $1")
        .bind(exam.uuid())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert!(flags.contains(&"TIMED_OUT".to_owned()));

    // A client cannot shorten the exam by calling its submit a timeout.
    let early = api.started_exam(Caller::new()).await;
    let early_deadline = api.deadline(&early).await;
    assert_eq!(api.leave(&early).await.status, 204);
    api.clock.set(early_deadline - Duration::seconds(60));
    let reply = api.submit(&early, "timeout", &[]).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["reason"], "user");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_user_submit_after_server_close() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let deadline = api.deadline(&exam).await;
    assert_eq!(api.leave(&exam).await.status, 204);
    api.clock.set(deadline + Duration::seconds(20));
    sweeper::run_once(&api.state).await;
    let before = grade_of(&api, &exam).await.raw;
    let late = api
        .submit(&exam, "user", &right_answers(&api, &exam, 10))
        .await;
    assert_eq!(late.status, 409);
    assert_eq!(late.code(), "SECTION_LOCKED");
    assert_eq!(grade_of(&api, &exam).await.raw, before);
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
    let repeat = api.submit(&exam, "timeout", &[]).await;
    assert_eq!(repeat.status, 200);
    assert_eq!(repeat.json()["reason"], "timeout");
    assert_eq!(repeat.json()["state"], "graded");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_submit_needs_started_exam_and_lease() {
    let api = Api::new().await;
    let waiting = api.new_exam(Caller::new()).await;
    let early = api.submit(&waiting, "user", &[]).await;
    assert_eq!(
        (early.status, early.code().as_str()),
        (409, "INVALID_TRANSITION")
    );

    let exam = api.started_exam(Caller::new()).await;
    let wrong = Exam {
        token: format!("{}x", exam.token),
        ..exam.clone()
    };
    let lost = api.submit(&wrong, "user", &[]).await;
    assert_eq!(
        (lost.status, lost.code().as_str()),
        (409, "ATTEMPT_LEASE_LOST")
    );
    let stranger = Exam {
        caller: Caller::new(),
        ..exam.clone()
    };
    assert_eq!(api.submit(&stranger, "user", &[]).await.status, 404);
    // Bad shapes.
    let bad = api
        .call(
            exam.caller,
            support::post(&format!("/api/v1/attempts/{}/submit", exam.id))
                .json(&json!({"lease_token": exam.token, "reason": "later", "user_id": "x"})),
        )
        .await;
    assert_eq!(bad.status, 422);
    assert_eq!(api.column(&exam, "submitted_at").await, None);

    let done = api
        .submit(&exam, "user", &right_answers(&api, &exam, 2))
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    // Operations that arrive after the submit are kept aside and never graded.
    let late = api
        .save(
            exam.caller,
            &exam.id,
            &exam.token,
            &[op(&exam.questions[10], 1, json!("a11"), api.now())],
        )
        .await;
    assert_eq!(
        (late.status, late.code().as_str()),
        (409, "ALREADY_SUBMITTED")
    );
    let aside = api
        .db
        .count("SELECT count(*) FROM attempt_ops WHERE outcome = 'aside'")
        .await;
    assert_eq!(aside, 1);
    assert_eq!(grade_of(&api, &exam).await.raw, 2);
    // Every call of the clock refuses a submitted attempt, and leave is quiet.
    assert_eq!(api.heartbeat(&exam, None).await.code(), "ALREADY_SUBMITTED");
    assert_eq!(
        api.event(&exam, "tab_hidden", 9).await.code(),
        "ALREADY_SUBMITTED"
    );
    assert_eq!(api.leave(&exam).await.status, 204);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r21_band_from_active_table() {
    let api = Api::new().await;
    let first = api.started_exam(Caller::new()).await;
    let reply = api
        .submit(&first, "user", &right_answers(&api, &first, 30))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let grade = grade_of(&api, &first).await;
    assert_eq!((grade.raw, grade.max), (30, 40));
    assert_eq!(grade.band, Some(7.0));
    assert_eq!(grade.table, Some(1));
    assert!(grade.flags.is_empty());

    let version = band_tables::insert_version(
        &api.db.pool,
        "listening",
        &json!([{"band": 8.0, "min_raw": 30, "max_raw": 40},
                {"band": 4.0, "min_raw": 11, "max_raw": 29}]),
        "test table",
        true,
        None,
        api.now(),
    )
    .await
    .unwrap();
    assert_eq!(version, 2);
    let second = api.started_exam(Caller::new()).await;
    api.submit(&second, "user", &right_answers(&api, &second, 30))
        .await;
    let grade = grade_of(&api, &second).await;
    assert_eq!((grade.band, grade.table), (Some(8.0), Some(2)));
    // The old grade is not recomputed.
    let old = grade_of(&api, &first).await;
    assert_eq!((old.band, old.table), (Some(7.0), Some(1)));
    let active: i64 = api
        .db
        .count("SELECT count(*) FROM band_table_versions WHERE skill = 'listening' AND active")
        .await;
    assert_eq!(active, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r21_no_band_cases() {
    let api = Api::new().await;
    // Under the lowest row of the table.
    let low = api.started_exam(Caller::new()).await;
    api.submit(&low, "user", &right_answers(&api, &low, 10))
        .await;
    let grade = grade_of(&api, &low).await;
    assert_eq!((grade.raw, grade.band), (10, None));
    assert_eq!(grade.note.as_deref(), Some("BELOW_4"));
    assert_eq!(grade.table, None);

    // A question with no key: not scored, no band.
    let partial = api.started_exam(Caller::new()).await;
    let mut body = support::answers_body(&partial.snapshot);
    let items = body["items"].as_array_mut().unwrap();
    items.retain(|item| item["number"] != 7);
    api.content.answer_answers(Ok(body));
    api.submit(&partial, "user", &right_answers(&api, &partial, 30))
        .await;
    let grade = grade_of(&api, &partial).await;
    assert_eq!((grade.raw, grade.max, grade.band), (29, 39, None));
    assert!(grade.flags.contains(&"INCOMPLETE_TEST".to_owned()));
    let items: Value = sqlx::query_scalar("SELECT items FROM attempt_grades WHERE attempt_id = $1")
        .bind(partial.uuid())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let seven = &items.as_array().unwrap()[6];
    assert_eq!(seven["number"], 7);
    assert_eq!(seven["correct"], false);
    assert_eq!(seven["accepted"], json!([]));
    assert!(seven.get("reason").is_none());

    // No active table: only the number of right answers.
    sqlx::query("UPDATE band_table_versions SET active = false WHERE skill = 'listening'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let plain = api.started_exam(Caller::new()).await;
    api.submit(&plain, "user", &right_answers(&api, &plain, 30))
        .await;
    let grade = grade_of(&api, &plain).await;
    assert_eq!(
        (grade.raw, grade.max, grade.band, grade.note),
        (30, 40, None, None)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r21_band_table_validation() {
    let api = Api::new().await;
    let before = api
        .db
        .count("SELECT count(*) FROM band_table_versions")
        .await;
    let bad = [
        json!([{"band": 7.0, "min_raw": 30, "max_raw": 32}, {"band": 6.5, "min_raw": 32, "max_raw": 35}]),
        json!([{"band": 7.0, "min_raw": 31, "max_raw": 30}]),
        json!([{"band": 7.0, "min_raw": 30, "max_raw": 45}]),
        json!([{"band": 7.3, "min_raw": 30, "max_raw": 31}]),
        json!([{"band": 9.5, "min_raw": 30, "max_raw": 31}]),
        json!([]),
        json!("rows"),
    ];
    for rows in bad {
        let result = band_tables::insert_version(
            &api.db.pool,
            "listening",
            &rows,
            "x",
            true,
            None,
            api.now(),
        )
        .await;
        assert!(matches!(result, Err(InsertError::Invalid(_))), "{rows}");
    }
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM band_table_versions")
            .await,
        before
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM band_table_versions WHERE skill = 'listening' AND active")
            .await,
        1
    );
    // The seeded table is valid, covers 11 to 40 and is an estimate with a note.
    let mut conn = api.db.pool.acquire().await.unwrap();
    let table = band_tables::active(&mut conn, "listening")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(table.version, 1);
    for raw in 11..=40 {
        assert!(band::lookup(&table.rows, raw).is_some(), "{raw}");
    }
    assert_eq!(band::lookup(&table.rows, 10), None);
    assert_eq!(band::lookup(&table.rows, 16), Some(5.0));
    assert_eq!(band::lookup(&table.rows, 23), Some(6.0));
    assert_eq!(band::lookup(&table.rows, 35), Some(8.0));
    let note: String = sqlx::query_scalar(
        "SELECT note FROM band_table_versions WHERE skill = 'listening' AND version = 1",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert!(note.contains("anchors from ielts.org"));
    // Reading is stored and not used.
    assert!(
        band_tables::active(&mut conn, "reading")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r08_content_down_leaves_submitted() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    api.content.answer_answers(Err(ContentError::Unavailable));
    let reply = api
        .submit(&exam, "user", &right_answers(&api, &exam, 40))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["state"], "submitted");
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 0);
    assert_eq!(api.outbox_names().await, ["practice.attempt.submitted.v1"]);
    let asked = api.content.answers_asked().len();
    // Not due yet: no call to content.
    api.clock.advance(10);
    sweeper::run_once(&api.state).await;
    assert_eq!(api.content.answers_asked().len(), asked);
    // Due after 30 s: one call, which fails, and the wait doubles.
    api.clock.advance(21);
    sweeper::run_once(&api.state).await;
    assert_eq!(api.content.answers_asked().len(), asked + 1);
    sweeper::run_once(&api.state).await;
    assert_eq!(api.content.answers_asked().len(), asked + 1);
    let attempts: i32 = sqlx::query_scalar("SELECT grade_attempts FROM attempts WHERE id = $1")
        .bind(exam.uuid())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(attempts, 2);
    let wait: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (grade_retry_at - $2))::float8 FROM attempts WHERE id = $1",
    )
    .bind(exam.uuid())
    .bind(api.now())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert!((59.0..=61.0).contains(&wait), "{wait}");
    // Content comes back: the next due tick grades once.
    api.content
        .answer_answers(Ok(support::answers_body(&exam.snapshot)));
    api.clock.advance(61);
    let report = sweeper::run_once(&api.state).await;
    assert_eq!(report.graded, 1);
    assert_eq!(grade_of(&api, &exam).await.raw, 38);
    sweeper::run_once(&api.state).await;
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
    assert_eq!(
        api.status_of(exam.caller, &exam.id).await.json()["state"],
        "graded"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_grade_events_hold_no_answers() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let secret = "zzsecretgiven";
    let ops = vec![
        op(&exam.questions[0], 1, json!(secret), api.now()),
        api.right(&exam, 2, 1),
        op(&exam.questions[38], 1, json!(["south", "north"]), api.now()),
    ];
    let reply = api.submit(&exam, "user", &ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let payloads: Vec<(String, Value)> =
        sqlx::query_as("SELECT subject, payload FROM outbox_events ORDER BY created_at, event_id")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(payloads.len(), 2);
    let submitted = payloads[0].1.as_object().unwrap();
    let mut names: Vec<&str> = submitted.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["attempt_id", "kind", "mode", "skill"]);
    assert_eq!(payloads[0].1["kind"], "objective");
    let graded = payloads[1].1.as_object().unwrap();
    let mut names: Vec<&str> = graded.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "attempt_id",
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
    assert_eq!(graded["raw"], 3);
    assert_eq!(graded["wrong_question_ids"].as_array().unwrap().len(), 37);
    let text = format!("{}{}", payloads[0].1, payloads[1].1);
    for hidden in [secret, "north", "south", &exam.token, "ls_"] {
        assert!(!text.contains(hidden), "{hidden}");
    }
    let event_id: uuid::Uuid =
        sqlx::query_scalar("SELECT event_id FROM attempt_grades WHERE attempt_id = $1")
            .bind(exam.uuid())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    let in_outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE event_id = $1 AND subject = 'practice.attempt.graded.v1'",
    )
    .bind(event_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(in_outbox, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_concurrent_sweepers_and_request() {
    let api = Arc::new(Api::new().await);
    let exam = api.started_exam(Caller::new()).await;
    let deadline = api.deadline(&exam).await;
    assert_eq!(api.leave(&exam).await.status, 204);
    api.clock.set(deadline + Duration::seconds(20));
    let (a, b, c) = (api.clone(), api.clone(), api.clone());
    let e = exam.clone();
    let tick_one = tokio::spawn(async move { sweeper::run_once(&a.state).await });
    let tick_two = tokio::spawn(async move { sweeper::run_once(&b.state).await });
    let submit = tokio::spawn(async move { c.submit(&e, "user", &[]).await });
    let (one, two, third) = (
        tick_one.await.unwrap(),
        tick_two.await.unwrap(),
        submit.await.unwrap(),
    );
    assert_eq!(one.failed + two.failed, 0);
    assert!(
        third.status == 200 || (third.status == 409 && third.code() == "SECTION_LOCKED"),
        "{}",
        third.text()
    );
    // Whatever tick or call lost the race, the work is done once.
    sweeper::run_once(&api.state).await;
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
    assert_eq!(
        api.outbox_names().await,
        [
            "practice.attempt.submitted.v1",
            "practice.attempt.graded.v1"
        ]
    );
    assert_eq!(
        api.status_of(exam.caller, &exam.id).await.json()["state"],
        "graded"
    );
}

fn contract_paths() -> std::collections::BTreeSet<String> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/api/openapi/practice.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let mut paths = std::collections::BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        if line == "paths:" {
            inside = true;
        } else if inside && !line.starts_with(' ') && !line.is_empty() {
            break;
        } else if inside
            && let Some(path) = line.strip_prefix("  /")
            && let Some(path) = path.strip_suffix(':')
        {
            paths.insert(format!("/{path}"));
        }
    }
    paths
}

#[test]
fn t1_54_routes_in_contract() {
    let served: std::collections::BTreeSet<String> = practice::api::route_paths()
        .into_iter()
        .filter(|path| *path != "/ready")
        .map(str::to_owned)
        .collect();
    let mut contract = contract_paths();
    // The result call is the one still missing.
    assert!(contract.remove("/api/v1/attempts/{attempt_id}/result"));
    contract.remove("/health");
    assert_eq!(served, contract);
}
