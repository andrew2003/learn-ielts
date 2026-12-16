//! Grading events become error rows, once (F09-R01, F09-R05, F09-R06, F09-R14).

#![cfg(test)]

use crate::support;

use serde_json::json;
use support::{Api, attempt_detail, detail_question, questions, wrong_ids};
use uuid::Uuid;

#[tokio::test]
async fn f09_r01_graded_event_makes_one_error_per_wrong_question() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(40, 22), api.now());
    api.receive(&detail, false).await;
    let report = api.sweep().await;
    assert_eq!((report.applied, report.skipped, report.failed), (1, 0, 0));
    let db = &api.db;
    assert_eq!(db.count("SELECT count(*) FROM error_instances").await, 22);
    assert_eq!(
        db.count("SELECT count(*) FROM error_instances WHERE pattern_id IS NOT NULL")
            .await,
        22
    );
    assert_eq!(db.count("SELECT count(*) FROM error_patterns").await, 1);
    assert_eq!(
        db.count("SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'")
            .await,
        22
    );
    assert_eq!(db.count("SELECT count(*) FROM correct_answers").await, 18);
    assert_eq!(
        db.count("SELECT count(*) FROM graded_events WHERE applied_at IS NOT NULL")
            .await,
        1
    );
    let payload: serde_json::Value =
        sqlx::query_scalar("SELECT payload FROM outbox_events LIMIT 1")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    let keys: Vec<&str> = payload
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["cause", "code", "error_id", "mode", "pattern_id", "skill"]
    );
    assert_eq!(payload["cause"], "NEEDS_CHECK");
    assert_eq!(payload["code"], "FORM_COMPLETION");
    let owner: i64 = sqlx::query_scalar("SELECT count(*) FROM error_instances WHERE user_id = $1")
        .bind(user)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(owner, 22);
}

#[tokio::test]
async fn f09_r06_same_graded_event_twice_does_not_double_errors() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(40, 22), api.now());
    api.receive(&detail, false).await;
    // The same grade under a new event id is one inbox row.
    api.receive(&detail, false).await;
    assert_eq!(api.db.count("SELECT count(*) FROM graded_events").await, 1);
    api.sweep().await;
    let again = api.sweep().await;
    assert_eq!((again.applied, again.skipped, again.failed), (0, 0, 0));
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        22
    );
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'"
            )
            .await,
        22
    );
    // Even when the row is made pending again, the unique key keeps one row per question.
    sqlx::query("UPDATE graded_events SET applied_at = NULL")
        .execute(&api.db.pool)
        .await
        .unwrap();
    api.sweep().await;
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        22
    );
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'"
            )
            .await,
        22
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM correct_answers").await,
        18
    );
}

#[tokio::test]
async fn f09_r06_slice_1_attempts_load_again() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut details = Vec::new();
    for wrong in [3, 5, 0] {
        let detail = attempt_detail(
            user,
            Uuid::now_v7(),
            1,
            &[],
            questions(10, wrong),
            api.now(),
        );
        api.receive(&detail, false).await;
        details.push(detail);
    }
    api.sweep().await;
    api.sweep().await;
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        8
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM correct_answers").await,
        22
    );
    // A second replay of all three: the same events arrive again.
    for detail in &details {
        api.receive(detail, false).await;
    }
    api.sweep().await;
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        8
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM correct_answers").await,
        22
    );
    assert_eq!(api.db.count("SELECT count(*) FROM graded_events").await, 3);
}

#[tokio::test]
async fn f09_r14_regrade_that_makes_a_question_right_removes_the_error() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let first = attempt_detail(user, attempt, 1, &[], questions(10, 4), api.now());
    api.receive(&first, false).await;
    api.sweep().await;
    let target = first.questions[0].question_id;
    // The learner already said why question 2 was wrong.
    let kept = first.questions[1].question_id;
    sqlx::query(
        "UPDATE error_instances SET cause = 'CARELESS', cause_by = 'user', disputed_at = now() \
         WHERE question_id = $1",
    )
    .bind(kept)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let mut second = first.clone();
    second.grade_version = 2;
    second.questions[0].correct = true;
    second.questions[0].given = json!("key");
    second.questions[1].accepted = vec!["other key".to_owned()];
    api.receive(&second, true).await;
    api.sweep().await;
    let removed: (bool, Option<String>) = sqlx::query_as(
        "SELECT removed_at IS NOT NULL, removed_reason FROM error_instances WHERE question_id = $1",
    )
    .bind(target)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(removed, (true, Some("REGRADED_CORRECT".to_owned())));
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE removed_at IS NULL")
            .await,
        3
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM correct_answers").await,
        7
    );
    let row: (String, String, bool, serde_json::Value) = sqlx::query_as(
        "SELECT cause, cause_by, disputed_at IS NOT NULL, correct FROM error_instances \
         WHERE question_id = $1",
    )
    .bind(kept)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(row.0, "CARELESS");
    assert_eq!(row.1, "user");
    assert!(row.2);
    assert_eq!(row.3, json!(["other key"]));
    // No new error event for a flip.
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'"
            )
            .await,
        4
    );
    // Version 3 makes it wrong again.
    let mut third = second.clone();
    third.grade_version = 3;
    third.questions[0].correct = false;
    third.questions[0].given = json!("x");
    api.receive(&third, true).await;
    api.sweep().await;
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE removed_at IS NULL")
            .await,
        4
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM correct_answers").await,
        6
    );
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'"
            )
            .await,
        4
    );
}

fn answered_and_wrong(body: &serde_json::Value) -> (i64, i64) {
    (
        body["totals"]["answered"].as_i64().unwrap_or(-1),
        body["totals"]["wrong"].as_i64().unwrap_or(-1),
    )
}

#[tokio::test]
async fn f09_r14_regrade_that_makes_a_right_question_wrong_leaves_no_right_row() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let first = attempt_detail(user, attempt, 1, &[], questions(10, 3), api.now());
    api.receive(&first, false).await;
    api.sweep().await;
    api.clock.advance(1);
    let before = api.get_as(user, "/api/v1/errors/stats").await;
    assert_eq!(before.status, 200, "{}", before.text());
    assert_eq!(answered_and_wrong(&before.json()), (10, 3));
    let target = first.questions[9].question_id;
    let mut second = first.clone();
    second.grade_version = 2;
    second.questions[9].correct = false;
    second.questions[9].given = json!("x");
    api.receive(&second, true).await;
    api.sweep().await;
    let rights: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM correct_answers WHERE attempt_id = $1 AND question_id = $2",
    )
    .bind(attempt)
    .bind(target)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(rights, 0);
    let counted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM error_instances WHERE question_id = $1 AND removed_at IS NULL \
         AND excluded_reason IS NULL AND disputed_at IS NULL",
    )
    .bind(target)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(counted, 1);
    api.clock.advance(1);
    let after = api.get_as(user, "/api/v1/errors/stats").await;
    assert_eq!(after.status, 200, "{}", after.text());
    assert_eq!(answered_and_wrong(&after.json()), (10, 4));
}

#[tokio::test]
async fn f09_r14_older_grade_version_after_a_newer_one_is_superseded() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let one = attempt_detail(user, attempt, 1, &[], questions(10, 4), api.now());
    let mut two = one.clone();
    two.grade_version = 2;
    two.questions[0].correct = true;
    // Both pending: version 2 never starts before version 1.
    api.receive(&one, false).await;
    api.receive(&two, true).await;
    let first = api.sweep().await;
    assert_eq!(first.applied, 1);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE removed_at IS NULL")
            .await,
        4
    );
    api.sweep().await;
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE removed_at IS NULL")
            .await,
        3
    );
    // Version 1 of another attempt arrives after its version 2 was applied.
    let attempt_b = Uuid::now_v7();
    let b2 = attempt_detail(user, attempt_b, 2, &[], questions(5, 1), api.now());
    api.receive(&b2, true).await;
    api.sweep().await;
    let b1 = attempt_detail(user, attempt_b, 1, &[], questions(5, 3), api.now());
    api.receive(&b1, false).await;
    let late = api.sweep().await;
    assert_eq!((late.applied, late.skipped), (0, 1));
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT skipped_reason FROM graded_events WHERE attempt_id = $1 AND grade_version = 1",
    )
    .bind(attempt_b)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("SUPERSEDED"));
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE removed_at IS NULL")
            .await,
        4
    );
}

#[tokio::test]
async fn f09_r01_practice_down_retries_with_back_off() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let detail = attempt_detail(user, attempt, 1, &[], questions(10, 3), api.now());
    api.receive(&detail, false).await;
    api.practice
        .fail_detail(attempt, 1, learning::practice::DetailError::Unavailable);
    let down = api.sweep().await;
    assert_eq!((down.applied, down.failed), (0, 1));
    let (failures, wait): (i32, i64) = sqlx::query_as(
        "SELECT apply_failures, EXTRACT(EPOCH FROM apply_retry_at - $1)::bigint FROM graded_events",
    )
    .bind(api.now())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!((failures, wait), (1, 30));
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        0
    );
    // Before the time, nothing is asked.
    let calls = api.practice.detail_calls().len();
    api.clock.advance(10);
    let quiet = api.sweep().await;
    assert_eq!((quiet.applied, quiet.failed), (0, 0));
    assert_eq!(api.practice.detail_calls().len(), calls);
    // After the time and a good answer.
    api.practice.serve_detail(detail);
    api.clock.advance(25);
    let up = api.sweep().await;
    assert_eq!(up.applied, 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        3
    );
    // An attempt practice does not know is skipped.
    let ghost = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(3, 1), api.now());
    api.receive(&ghost, false).await;
    api.practice.fail_detail(
        ghost.attempt_id,
        1,
        learning::practice::DetailError::NotFound,
    );
    let gone = api.sweep().await;
    assert_eq!(gone.skipped, 1);
    let reason: Option<String> =
        sqlx::query_scalar("SELECT skipped_reason FROM graded_events WHERE attempt_id = $1")
            .bind(ghost.attempt_id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("NOT_FOUND"));
}

#[tokio::test]
async fn f09_r01_events_of_other_skills_are_skipped() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(5, 2), api.now());
    api.receive(&detail, false).await;
    sqlx::query("UPDATE graded_events SET skill = 'reading'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let report = api.sweep().await;
    assert_eq!(report.skipped, 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM error_instances").await,
        0
    );
    assert_eq!(api.practice.detail_calls().len(), 0);
}

#[tokio::test]
async fn f09_r05_interrupted_blank_is_excluded() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let questions = vec![
        detail_question(1, false, serde_json::Value::Null, &["a"]),
        detail_question(2, false, json!("zzz"), &["a"]),
    ];
    let detail = attempt_detail(
        user,
        Uuid::now_v7(),
        1,
        &["INTERRUPTED"],
        questions,
        api.now(),
    );
    api.receive(&detail, false).await;
    api.sweep().await;
    let rows: Vec<(i32, Option<String>, bool)> = sqlx::query_as(
        "SELECT question_number, excluded_reason, pattern_id IS NOT NULL FROM error_instances \
         ORDER BY question_number",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            (1, Some("INTERRUPTED_BLANK".to_owned()), false),
            (2, None, true)
        ]
    );
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'"
            )
            .await,
        1
    );
}

#[tokio::test]
async fn f09_r05_ai_key_question_is_excluded_until_the_key_is_reviewed() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let first = attempt_detail(
        user,
        attempt,
        1,
        &["AI_ANSWER_KEY"],
        questions(10, 3),
        api.now(),
    );
    let unreviewed = first.questions[2].question_id;
    let listed: Vec<Uuid> = wrong_ids(&first)
        .into_iter()
        .filter(|id| *id != unreviewed)
        .collect();
    api.receive_with(&first, false, &["AI_ANSWER_KEY".to_owned()], &listed)
        .await;
    api.sweep().await;
    let held: (Option<String>, bool) = sqlx::query_as(
        "SELECT excluded_reason, pattern_id IS NULL FROM error_instances WHERE question_id = $1",
    )
    .bind(unreviewed)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(held, (Some("AI_UNREVIEWED".to_owned()), true));
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.error.recorded.v1'"
            )
            .await,
        2
    );
    // The key was reviewed: a regrade lists the question as wrong.
    let mut second = first.clone();
    second.grade_version = 2;
    api.receive_with(&second, true, &[], &wrong_ids(&second))
        .await;
    api.sweep().await;
    let lifted: (Option<String>, bool) = sqlx::query_as(
        "SELECT excluded_reason, pattern_id IS NOT NULL FROM error_instances WHERE question_id = $1",
    )
    .bind(unreviewed)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(lifted, (None, true));
}

#[tokio::test]
async fn f09_r06_the_machine_labels_only_spelling() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let questions = vec![
        detail_question(1, false, json!("libary"), &["library"]),
        detail_question(2, false, json!("zebra"), &["library"]),
    ];
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    let rows: Vec<(i32, Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT i.question_number, i.cause, i.suggested_cause, p.cause \
         FROM error_instances i JOIN error_patterns p ON p.id = i.pattern_id \
         ORDER BY i.question_number",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            (
                1,
                Some("SPELLING".to_owned()),
                Some("SPELLING".to_owned()),
                "SPELLING".to_owned()
            ),
            (2, None, None, "NEEDS_CHECK".to_owned()),
        ]
    );
    let by: String =
        sqlx::query_scalar("SELECT cause_by FROM error_instances WHERE question_number = 1")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(by, "system");
}

#[tokio::test]
async fn f09_r07_a_new_error_after_stable_makes_the_pattern_relapsed() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let first = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(5, 2), api.now());
    api.receive(&first, false).await;
    api.sweep().await;
    sqlx::query("UPDATE error_patterns SET status = 'stable'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    api.clock.advance(3600);
    let second = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(5, 1), api.now());
    api.receive(&second, false).await;
    api.sweep().await;
    let status: String = sqlx::query_scalar("SELECT status FROM error_patterns")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(status, "relapsed");
    // After `fixing` a new error leaves the status as it is.
    sqlx::query("UPDATE error_patterns SET status = 'fixing'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let third = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(5, 1), api.now());
    api.receive(&third, false).await;
    api.sweep().await;
    let status: String = sqlx::query_scalar("SELECT status FROM error_patterns")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(status, "fixing");
}
