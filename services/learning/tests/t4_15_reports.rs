//! "Report a wrong exercise" (F08-R02).

#![cfg(test)]

use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::grammar_sessions::{
    answer, begin, eight, exercises, finish_all, key, right, run_review, wrong,
};
use crate::support::{Api, Reply};

fn report_path(exercise_id: &str) -> String {
    format!("/api/v1/grammar/exercises/{exercise_id}/report")
}

async fn report(api: &Api, user: Uuid, exercise_id: &str, body: &Value) -> Reply {
    api.post_as(user, &report_path(exercise_id), body, Some(&key()))
        .await
}

async fn state_of(api: &Api, exercise_id: &str) -> String {
    sqlx::query_scalar("SELECT state FROM grammar_exercises WHERE exercise_id = $1")
        .bind(Uuid::parse_str(exercise_id).unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn rows(api: &Api, exercise_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM grammar_exercise_reports WHERE exercise_id = $1")
        .bind(Uuid::parse_str(exercise_id).unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

fn has(session: &Value, exercise_id: &str) -> bool {
    exercises(session).iter().any(|(id, _)| id == exercise_id)
}

#[tokio::test]
async fn f08_r02_report_204_hides_the_exercise_from_this_learner_only() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let lesson = begin(&api, a, "lesson").await;
    let e1 = exercises(&lesson)[0].0.clone();
    finish_all(&api, a, &lesson).await;
    let reply = report(&api, a, &e1, &json!({"reason": "typo"})).await;
    assert_eq!(reply.status, 204, "{}", reply.text());
    let review = begin(&api, a, "review").await;
    assert!(!has(&review, &e1));
    let other = begin(&api, b, "lesson").await;
    assert!(has(&other, &e1));
}

#[tokio::test]
async fn f08_r02_a_reported_exercise_leaves_the_counted_numbers() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let list = exercises(&session);
    let (e1, kind1) = &list[0];
    let (e2, _) = &list[1];
    let reply = answer(&api, user, &session, e1, &wrong(kind1)).await;
    assert_eq!(reply.status, 200);
    let value = right(&api, e2).await;
    answer(&api, user, &session, e2, &value).await;
    assert_eq!(
        report(&api, user, e1, &json!({"reason": "wrong_answer"}))
            .await
            .status,
        204
    );
    let finished = finish_all(&api, user, &session).await;
    assert_eq!(finished["summary"]["answered"], 1);
    assert_eq!(finished["summary"]["correct"], 1);
    let old: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grammar_answers WHERE user_id = $1 AND exercise_id = $2 AND counted",
    )
    .bind(user)
    .bind(Uuid::parse_str(e1).unwrap())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(old, 1, "old answers are not rewritten");
}

#[tokio::test]
async fn f08_r02_second_report_updates_reason_and_note_and_stays_one_row() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let e1 = exercises(&session)[0].0.clone();
    let same = key();
    let body = json!({"reason": "typo", "note": " first "});
    for _ in 0..2 {
        let reply = api
            .post_as(user, &report_path(&e1), &body, Some(&same))
            .await;
        assert_eq!(reply.status, 204);
    }
    let reply = report(
        &api,
        user,
        &e1,
        &json!({"reason": "unclear", "note": "second"}),
    )
    .await;
    assert_eq!(reply.status, 204);
    assert_eq!(rows(&api, &e1).await, 1);
    let (reason, note): (String, Option<String>) =
        sqlx::query_as("SELECT reason, note FROM grammar_exercise_reports WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(
        (reason.as_str(), note.as_deref()),
        ("unclear", Some("second"))
    );
}

#[tokio::test]
async fn f08_r02_an_exercise_never_served_to_the_caller_is_404() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let session = begin(&api, a, "lesson").await;
    let served = exercises(&session)[0].0.clone();
    let random = Uuid::now_v7().to_string();
    assert_eq!(
        report(&api, b, &random, &json!({"reason": "typo"}))
            .await
            .status,
        404
    );
    assert_eq!(
        report(&api, b, &served, &json!({"reason": "typo"}))
            .await
            .status,
        404
    );
    assert_eq!(rows(&api, &served).await, 0);
}

#[tokio::test]
async fn f08_r02_three_different_learners_hold_the_exercise() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let users: Vec<Uuid> = (0..4).map(|_| Uuid::now_v7()).collect();
    let mut target = String::new();
    for user in &users {
        let session = begin(&api, *user, "lesson").await;
        if target.is_empty() {
            target = exercises(&session)[0].0.clone();
        }
    }
    for user in &users[..2] {
        let reply = report(&api, *user, &target, &json!({"reason": "wrong_answer"})).await;
        assert_eq!(reply.status, 204, "{}", reply.text());
    }
    for _ in 0..3 {
        report(&api, users[0], &target, &json!({"reason": "wrong_answer"})).await;
    }
    assert_eq!(state_of(&api, &target).await, "active");
    let typo_target = exercises(&begin(&api, Uuid::now_v7(), "lesson").await)
        .into_iter()
        .map(|(id, _)| id)
        .find(|id| *id != target)
        .unwrap();
    for user in &users[..3] {
        let reply = report(&api, *user, &typo_target, &json!({"reason": "typo"})).await;
        assert_eq!(reply.status, 204);
    }
    assert_eq!(state_of(&api, &typo_target).await, "active");
    let reply = report(
        &api,
        users[2],
        &target,
        &json!({"reason": "two_correct_answers"}),
    )
    .await;
    assert_eq!(reply.status, 204);
    assert_eq!(state_of(&api, &target).await, "held");
    let fresh = begin(&api, Uuid::now_v7(), "lesson").await;
    assert!(!has(&fresh, &target));
}

#[tokio::test]
async fn f08_r02_note_over_500_is_422_and_unknown_reason_is_422() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let e1 = exercises(&session)[0].0.clone();
    let long = report(
        &api,
        user,
        &e1,
        &json!({"reason": "typo", "note": "x".repeat(501)}),
    )
    .await;
    assert_eq!(long.status, 422);
    assert_eq!(long.json()["errors"][0]["field"], "note");
    assert_eq!(long.json()["errors"][0]["code"], "TOO_LONG");
    let fine = report(
        &api,
        user,
        &e1,
        &json!({"reason": "typo", "note": "x".repeat(500)}),
    )
    .await;
    assert_eq!(fine.status, 204);
    let reason = report(&api, user, &e1, &json!({"reason": "nope"})).await;
    assert_eq!(reason.status, 422);
    assert_eq!(reason.json()["errors"][0]["field"], "reason");
    let bare = api
        .post_as(user, &report_path(&e1), &json!({"reason": "typo"}), None)
        .await;
    assert_eq!(bare.status, 400);
}

#[tokio::test]
async fn f08_r02_open_session_keeps_the_exercise_but_the_answer_is_not_counted() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let e1 = exercises(&session)[0].0.clone();
    report(&api, user, &e1, &json!({"reason": "wrong_answer"})).await;
    let value = right(&api, &e1).await;
    let reply = answer(&api, user, &session, &e1, &value).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["correct"], true);
    let counted: bool = sqlx::query_scalar(
        "SELECT counted FROM grammar_answers WHERE user_id = $1 AND exercise_id = $2",
    )
    .bind(user)
    .bind(Uuid::parse_str(&e1).unwrap())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert!(!counted);
    let finished = finish_all(&api, user, &session).await;
    assert_eq!(finished["summary"]["answered"], 0);
}

#[tokio::test]
async fn f08_r02_a_review_never_asks_a_reported_exercise_again() {
    let api = Api::new().await;
    let _content = eight(&api).await;
    let user = Uuid::now_v7();
    let lesson = begin(&api, user, "lesson").await;
    let e1 = exercises(&lesson)[0].0.clone();
    finish_all(&api, user, &lesson).await;
    report(&api, user, &e1, &json!({"reason": "typo"})).await;
    let done = run_review(&api, user, 7, 7).await;
    assert_eq!(done["summary"]["answered"], 7);
}

#[tokio::test]
async fn f08_r01_contract_paths_served() {
    let served: Vec<&str> = learning::api::route_paths();
    assert!(served.contains(&"/api/v1/grammar/placement"));
    assert!(served.contains(&"/api/v1/grammar/exercises/{exercise_id}/report"));
}
