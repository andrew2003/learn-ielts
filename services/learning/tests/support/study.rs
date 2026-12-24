// Each test file uses a different part of these helpers.
#![allow(dead_code)]

use learning::identity::fake::FakeIdentity;
use serde_json::{Value, json};
use sqlx::Row;
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{Api, Reply};

pub const VN: &str = "Asia/Ho_Chi_Minh";

/// An API whose clock stands at `at` and whose learner lives in `tz`.
pub async fn api_in(tz: &str, at: OffsetDateTime) -> Api {
    let api = Api::new().await;
    api.clock.set(at);
    zone(&api, tz);
    api
}

/// What `identity` answers from now on. A copy taken earlier is asked again after five minutes.
pub fn zone(api: &Api, tz: &str) {
    api.identity.answer(FakeIdentity::profile_of(1, tz, 20));
}

pub fn span(from: OffsetDateTime, to: OffsetDateTime) -> Value {
    let at = |time: OffsetDateTime| time.format(&Rfc3339).unwrap();
    json!({
        "op_id": Uuid::now_v7(), "device": "phone", "from": at(from), "to": at(to),
        "kind": "dictation",
    })
}

pub async fn post_spans(api: &Api, user: Uuid, items: &[Value]) -> Reply {
    let reply = api
        .post_as(
            user,
            "/api/v1/activity",
            &json!({"items": items}),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply
}

pub async fn studied(api: &Api, user: Uuid, from: OffsetDateTime, to: OffsetDateTime) {
    post_spans(api, user, &[span(from, to)]).await;
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayRow {
    pub day: Date,
    pub seconds: i32,
    pub first_at: OffsetDateTime,
    pub last_at: OffsetDateTime,
}

pub async fn days(api: &Api, user: Uuid) -> Vec<DayRow> {
    sqlx::query(
        "SELECT day, seconds, first_at, last_at FROM study_days WHERE user_id = $1 ORDER BY day",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
    .iter()
    .map(|row| DayRow {
        day: row.get("day"),
        seconds: row.get("seconds"),
        first_at: row.get("first_at"),
        last_at: row.get("last_at"),
    })
    .collect()
}

/// The days of a learner as `(day, seconds)`.
pub async fn seconds_by_day(api: &Api, user: Uuid) -> Vec<(Date, i32)> {
    days(api, user)
        .await
        .into_iter()
        .map(|row| (row.day, row.seconds))
        .collect()
}

pub async fn streak(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, "/api/v1/streak").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// The `days` of a streak answer as `(date, state)`.
pub fn states(streak: &Value) -> Vec<(String, String)> {
    streak["days"]
        .as_array()
        .unwrap()
        .iter()
        .map(|day| {
            (
                day["date"].as_str().unwrap().to_owned(),
                day["state"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

pub fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(date, state)| ((*date).to_owned(), (*state).to_owned()))
        .collect()
}
