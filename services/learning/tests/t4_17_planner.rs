//! The planner as the daily session uses it: the data it reads comes from the tables, the
//! learner's own days and the rest of the service (F10-R02, F10-R03, F10-R06).

#![cfg(test)]

use serde_json::Value;
use time::Duration;
use uuid::Uuid;

use crate::support::Api;
use crate::support::daily::{VN, standard};

const DAILY: &str = "/api/v1/daily-session";

async fn studied(api: &Api, user: Uuid, days_ago: i64) {
    let to = api.now() - Duration::days(days_ago);
    sqlx::query(
        "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
         VALUES ($1, $2, 'phone', 'dictation', $3, $4, $4)",
    )
    .bind(user)
    .bind(Uuid::now_v7())
    .bind(to - Duration::minutes(10))
    .bind(to)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

async fn session(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, DAILY).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn reasons(session: &Value) -> Vec<String> {
    session["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["reason"]["code"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn f10_r03_three_days_without_study_gives_a_light_session_and_a_new_learner_does_not() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);

    let new_learner = Uuid::now_v7();
    assert_eq!(session(&api, new_learner).await["light"], false);

    let two_days_off = Uuid::now_v7();
    studied(&api, two_days_off, 3).await;
    assert_eq!(session(&api, two_days_off).await["light"], false);

    let three_days_off = Uuid::now_v7();
    studied(&api, three_days_off, 4).await;
    let light = session(&api, three_days_off).await;
    assert_eq!(light["light"], true);
    assert!(
        reasons(&light)
            .iter()
            .any(|code| code == "LIGHT_AFTER_BREAK"),
        "{light}"
    );
    let minutes: i64 = light["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["minutes"].as_i64().unwrap())
        .sum();
    assert_eq!(light["minutes_planned"], minutes);
    assert!(minutes <= 20, "{light}");

    let yesterday = Uuid::now_v7();
    studied(&api, yesterday, 1).await;
    assert_eq!(session(&api, yesterday).await["light"], false);
}

#[tokio::test]
async fn f10_r06_a_listening_day_removes_the_not_seen_reason() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);

    let rested = Uuid::now_v7();
    let first = session(&api, rested).await;
    assert_eq!(reasons(&first)[0], "SKILL_NOT_SEEN");

    let heard = Uuid::now_v7();
    let to = api.now() - Duration::days(2);
    sqlx::query(
        "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
         VALUES ($1, $2, 'phone', 'listening_practice', $3, $4, $4)",
    )
    .bind(heard)
    .bind(Uuid::now_v7())
    .bind(to - Duration::minutes(10))
    .bind(to)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let second = session(&api, heard).await;
    assert!(
        reasons(&second).iter().all(|code| code != "SKILL_NOT_SEEN"),
        "{second}"
    );
}
