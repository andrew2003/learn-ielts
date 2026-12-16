//! Error statistics and what leaves them (F09-R04, F09-R05, F09-R12).

#![cfg(test)]

use crate::support;

use learning::store::error_instances;
use serde_json::{Value, json};
use support::{Api, Seed, attempt_detail, detail_question, questions, seed_right};
use time::Duration;
use uuid::Uuid;

fn key() -> String {
    Uuid::now_v7().to_string()
}

/// The statistics one second after the rows were made, so that they fall before `to`.
async fn stats(api: &Api, user: Uuid, query: &str) -> Value {
    api.clock.advance(1);
    stats_now(api, user, query).await
}

async fn stats_now(api: &Api, user: Uuid, query: &str) -> Value {
    let reply = api
        .get_as(user, &format!("/api/v1/errors/stats{query}"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn totals(body: &Value) -> (i64, i64) {
    (
        body["totals"]["answered"].as_i64().unwrap(),
        body["totals"]["wrong"].as_i64().unwrap(),
    )
}

#[tokio::test]
async fn f09_r04_few_answers_say_not_enough_data() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let empty = stats(&api, user, "").await;
    assert_eq!(empty["range"], "30d");
    assert_eq!(empty["mode"], "all");
    assert_eq!(empty["totals"]["answered"], 0);
    assert_eq!(empty["totals"]["rate_per_100"], Value::Null);
    assert_eq!(empty["enough_data"], false);
    assert_eq!(empty["min_answers"], 30);
    assert_eq!(empty["previous"], Value::Null);
    assert_eq!(empty["by_cause"], json!([]));
    assert_eq!(empty["other_count"], 0);
    assert_eq!(empty["by_question_type"], json!([]));
    assert_eq!(empty["timeline"], json!([]));
    let skills = empty["by_skill"].as_array().unwrap();
    assert_eq!(skills.len(), 4);
    assert!(
        skills
            .iter()
            .all(|s| s["answered"] == 0 && s["rate_per_100"].is_null())
    );
    for _ in 0..29 {
        seed_right(&api.db, user, "practice", "form_completion", api.now()).await;
    }
    let few = stats(&api, user, "").await;
    assert_eq!(few["enough_data"], false);
    assert_eq!(few["totals"]["answered"], 29);
    assert_eq!(few["totals"]["rate_per_100"], 0.0);
    seed_right(
        &api.db,
        user,
        "practice",
        "form_completion",
        api.now() - Duration::hours(1),
    )
    .await;
    let enough = stats(&api, user, "").await;
    assert_eq!(enough["enough_data"], true);
    assert_eq!(enough["totals"]["answered"], 30);
    // Another range or mode with nothing in it never divides by zero.
    let none = stats(&api, user, "?range=7d&mode=exam").await;
    assert_eq!(none["totals"]["rate_per_100"], Value::Null);
    assert_eq!(none["by_skill"][0]["rate_per_100"], Value::Null);
}

#[tokio::test]
async fn f09_r04_bad_range_or_mode_is_a_422() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    for query in ["?range=1d", "?mode=speed", "?range=", "?range=7d&mode=x"] {
        let reply = api
            .get_as(user, &format!("/api/v1/errors/stats{query}"))
            .await;
        assert_eq!(reply.status, 422, "{query}");
        assert_eq!(reply.code(), "VALIDATION_FAILED");
    }
    let unauth = api
        .send(
            axum::http::Request::get("/api/v1/errors/stats")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(unauth.status, 401);
    let cached = api.get_as(user, "/api/v1/errors/stats").await;
    assert_eq!(cached.header("cache-control").as_deref(), Some("no-store"));
}

#[tokio::test]
async fn f09_r04_rates_modes_and_ranges() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let now = api.now();
    let day = |days: i64| now - Duration::days(days);
    let wrong = |mode: &'static str, at| {
        let mut seed = Seed::listening(user, at);
        seed.mode = mode;
        seed
    };
    for (mode, at, times) in [
        ("exam", day(5), 2),
        ("exam", day(7), 1),
        ("exam", day(20), 1),
        ("exam", day(60), 1),
        ("exam", now, 1),
        ("practice", day(5), 1),
        ("practice", day(60), 2),
    ] {
        for _ in 0..times {
            wrong(mode, at).insert(&api.db).await;
        }
    }
    for (mode, at, times) in [
        ("exam", day(5), 3),
        ("exam", day(20), 1),
        ("practice", day(20), 2),
    ] {
        for _ in 0..times {
            seed_right(&api.db, user, mode, "form_completion", at).await;
        }
    }
    let seven = stats_now(&api, user, "?range=7d").await;
    assert_eq!(totals(&seven), (7, 4));
    assert_eq!(seven["previous"], Value::Null);
    assert_eq!(seven["totals"]["rate_per_100"], 57.1);
    let thirty = stats_now(&api, user, "?range=30d&mode=all").await;
    assert_eq!(totals(&thirty), (11, 5));
    assert_eq!(
        thirty["previous"],
        json!({"answered": 3, "wrong": 3, "rate_per_100": 100.0})
    );
    let exam = stats_now(&api, user, "?mode=exam").await;
    assert_eq!(totals(&exam), (8, 4));
    assert_eq!(
        exam["previous"],
        json!({"answered": 1, "wrong": 1, "rate_per_100": 100.0})
    );
    let practice = stats_now(&api, user, "?mode=practice").await;
    assert_eq!(totals(&practice), (3, 1));
    assert_eq!(
        practice["previous"],
        json!({"answered": 2, "wrong": 2, "rate_per_100": 100.0})
    );
    let ninety = stats_now(&api, user, "?range=90d").await;
    assert_eq!(totals(&ninety), (14, 8));
    assert_eq!(ninety["previous"], Value::Null);
    // Skill, type and timeline of the 30 days.
    assert_eq!(thirty["by_skill"][0]["answered"], 11);
    assert_eq!(thirty["by_skill"][1]["answered"], 0);
    assert_eq!(
        thirty["by_question_type"][0]["question_type"],
        "form_completion"
    );
    assert_eq!(thirty["by_question_type"][0]["wrong"], 5);
    let dates: Vec<&str> = thirty["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["date"].as_str())
        .collect();
    let mut sorted = dates.clone();
    sorted.sort_unstable();
    assert_eq!(dates, sorted);
    assert_eq!(dates.len(), 3);
}

#[tokio::test]
async fn f09_r12_top_five_causes_and_other_count() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    for (cause, times) in [
        (Some("SPELLING"), 7),
        (Some("TRAP"), 6),
        (Some("NOT_HEARD"), 5),
        (None, 4),
        (Some("TOO_FAST"), 4),
        (Some("UNKNOWN_WORD"), 2),
        (Some("CARELESS"), 1),
    ] {
        for _ in 0..times {
            let mut seed = Seed::listening(user, api.now());
            seed.cause = cause;
            seed.insert(&api.db).await;
        }
    }
    let body = stats(&api, user, "").await;
    let causes: Vec<&str> = body["by_cause"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["cause"].as_str())
        .collect();
    assert_eq!(
        causes,
        ["SPELLING", "TRAP", "NOT_HEARD", "NEEDS_CHECK", "TOO_FAST"]
    );
    assert_eq!(body["other_count"], 3);
    let listed: i64 = body["by_cause"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["count"].as_i64())
        .sum();
    assert_eq!(listed + body["other_count"].as_i64().unwrap(), 29);
    assert_eq!(body["by_cause"][0]["share"], 0.241);
}

#[tokio::test]
async fn f09_r04_stats_are_only_the_callers() {
    let api = Api::new().await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    for _ in 0..3 {
        Seed::listening(a, api.now()).insert(&api.db).await;
    }
    Seed::listening(b, api.now()).insert(&api.db).await;
    seed_right(&api.db, b, "practice", "form_completion", api.now()).await;
    assert_eq!(totals(&stats(&api, a, "").await), (3, 3));
    assert_eq!(totals(&stats(&api, b, "").await), (2, 1));
    // A user id in the query is not read.
    assert_eq!(
        totals(&stats(&api, b, &format!("?user_id={a}")).await),
        (2, 1)
    );
}

#[tokio::test]
async fn f09_r04_regrade_to_right_moves_the_error_into_answered() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let first = attempt_detail(user, attempt, 1, &[], questions(10, 3), api.now());
    api.receive(&first, false).await;
    api.sweep().await;
    assert_eq!(totals(&stats(&api, user, "").await), (10, 3));
    let mut second = first.clone();
    second.grade_version = 2;
    second.questions[0].correct = true;
    api.receive(&second, true).await;
    api.sweep().await;
    assert_eq!(totals(&stats(&api, user, "").await), (10, 2));
}

#[tokio::test]
async fn f09_r05_each_of_the_five_kinds_is_left_out_of_the_numbers() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    // Left out by the applier: an unreviewed key and an interrupted blank.
    let held = attempt_detail(
        user,
        Uuid::now_v7(),
        1,
        &["AI_ANSWER_KEY"],
        vec![detail_question(1, false, json!("x"), &["a"])],
        api.now(),
    );
    api.receive_with(&held, false, &["AI_ANSWER_KEY".to_owned()], &[])
        .await;
    let blank = attempt_detail(
        user,
        Uuid::now_v7(),
        1,
        &["INTERRUPTED"],
        vec![detail_question(1, false, Value::Null, &["a"])],
        api.now(),
    );
    api.receive(&blank, false).await;
    // One attempt with four wrong answers and two right ones.
    let main = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(6, 4), api.now());
    api.receive(&main, false).await;
    api.sweep().await;
    let reasons: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT excluded_reason FROM error_instances WHERE attempt_id IN ($1, $2) ORDER BY 1",
    )
    .bind(held.attempt_id)
    .bind(blank.attempt_id)
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        reasons,
        [
            Some("AI_UNREVIEWED".to_owned()),
            Some("INTERRUPTED_BLANK".to_owned())
        ]
    );
    assert_eq!(totals(&stats(&api, user, "").await), (6, 4));
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM error_instances WHERE attempt_id = $1 ORDER BY question_number",
    )
    .bind(main.attempt_id)
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    // DISPUTED, by the learner's call.
    let path = format!("/api/v1/errors/{}/dispute", ids[1]);
    assert_eq!(
        api.post_as(user, &path, &json!({}), Some(&key()))
            .await
            .status,
        200
    );
    assert_eq!(totals(&stats(&api, user, "").await), (5, 3));
    // POOR_AUDIO and REPORTED_WRONG, by the store (no screen reports them yet).
    let mut conn = api.db.pool.acquire().await.unwrap();
    let now = api.now();
    assert!(
        error_instances::exclude(&mut conn, user, ids[2], "POOR_AUDIO", now)
            .await
            .unwrap()
    );
    assert_eq!(totals(&stats(&api, user, "").await), (4, 2));
    assert!(
        error_instances::exclude(&mut conn, user, ids[3], "REPORTED_WRONG", now)
            .await
            .unwrap()
    );
    assert_eq!(totals(&stats(&api, user, "").await), (3, 1));
    // Another reason is not overwritten; a reason is cleared only as itself.
    assert!(
        !error_instances::exclude(&mut conn, user, ids[2], "REPORTED_WRONG", now)
            .await
            .unwrap()
    );
    assert!(
        !error_instances::clear_exclusion(&mut conn, user, ids[2], "REPORTED_WRONG", now)
            .await
            .unwrap()
    );
    assert!(
        error_instances::clear_exclusion(&mut conn, user, ids[2], "POOR_AUDIO", now)
            .await
            .unwrap()
    );
    assert_eq!(totals(&stats(&api, user, "").await), (4, 2));
    // Another learner's row is not touched.
    assert!(
        !error_instances::exclude(&mut conn, Uuid::now_v7(), ids[0], "POOR_AUDIO", now)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn f09_r05_withdrawing_a_dispute_counts_the_error_again() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut errors = Vec::new();
    for _ in 0..3 {
        errors.push(Seed::listening(user, api.now()).insert(&api.db).await);
    }
    seed_right(&api.db, user, "practice", "form_completion", api.now()).await;
    assert_eq!(totals(&stats(&api, user, "").await), (4, 3));
    let path = format!("/api/v1/errors/{}/dispute", errors[0]);
    api.post_as(user, &path, &json!({}), Some(&key())).await;
    api.post_as(user, &path, &json!({}), Some(&key())).await;
    assert_eq!(totals(&stats(&api, user, "").await), (3, 2));
    let first = api.delete_as(user, &path, Some(&key())).await;
    let second = api.delete_as(user, &path, Some(&key())).await;
    assert_eq!((first.status, second.status), (200, 200));
    assert_eq!(totals(&stats(&api, user, "").await), (4, 3));
}

#[tokio::test]
async fn f09_r04_a_removed_error_is_in_neither_number() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let error = Seed::listening(user, api.now()).insert(&api.db).await;
    sqlx::query("UPDATE error_instances SET removed_at = now(), removed_reason = 'REGRADED_CORRECT' WHERE id = $1")
        .bind(error)
        .execute(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(totals(&stats(&api, user, "").await), (0, 0));
}
