//! `GET /api/v1/progress/vocab`: counts and rates of the learner's own word cards (F07-R13).

#![cfg(test)]

use learning::vocab::schedule::local_date;
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::Api;
use crate::support::vocab::card;

/// The instant the study day `days` after today starts: 17:00 UTC of the day before it.
fn day_start(api: &Api, days: i64) -> OffsetDateTime {
    let day = today(api) + Duration::days(days);
    day.midnight().assume_utc() - Duration::hours(7)
}

fn today(api: &Api) -> Date {
    local_date(api.now())
}

/// One line of the review log, `days` study days from today.
async fn review(
    api: &Api,
    user: Uuid,
    card: Uuid,
    memory: &str,
    rating: &str,
    at: OffsetDateTime,
) -> Uuid {
    let op = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO reviews (user_id, op_id, card_id, memory, game, rating, elapsed_ms, \
         reviewed_at, local_date, received_at) \
         VALUES ($1, $2, $3, $4, 'flashcard', $5, 1000, $6, $7, $6)",
    )
    .bind(user)
    .bind(op)
    .bind(card)
    .bind(memory)
    .bind(rating)
    .bind(at)
    .bind(local_date(at))
    .execute(&api.db.pool)
    .await
    .unwrap();
    op
}

async fn undo(api: &Api, user: Uuid, card: Uuid, memory: &str, of: Uuid, at: OffsetDateTime) {
    sqlx::query(
        "INSERT INTO reviews (user_id, op_id, card_id, memory, elapsed_ms, reviewed_at, \
         local_date, undo_op_id, received_at) VALUES ($1, $2, $3, $4, 0, $5, $6, $7, $5)",
    )
    .bind(user)
    .bind(Uuid::now_v7())
    .bind(card)
    .bind(memory)
    .bind(at)
    .bind(local_date(at))
    .bind(of)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

async fn memory(
    api: &Api,
    card: Uuid,
    memory: &str,
    reps: i32,
    stability: f32,
    due: OffsetDateTime,
) {
    sqlx::query(
        "UPDATE card_memories SET reps = $3, stability = $4, due_at = $5 \
         WHERE card_id = $1 AND memory = $2",
    )
    .bind(card)
    .bind(memory)
    .bind(reps)
    .bind(stability)
    .bind(due)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

async fn set(api: &Api, card: Uuid, change: &'static str) {
    sqlx::query(change)
        .bind(card)
        .execute(&api.db.pool)
        .await
        .unwrap();
}

async fn progress(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, "/api/v1/progress/vocab").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn by_memory<'a>(body: &'a Value, memory: &str) -> &'a Value {
    body["by_memory"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["memory"] == memory)
        .unwrap()
}

fn due(body: &Value) -> Vec<i64> {
    body["forecast"]
        .as_array()
        .unwrap()
        .iter()
        .map(|day| day["due_count"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn f07_r13_states_retention_and_forecast() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let pool = &api.db.pool;
    card(pool, user, "new").await;
    let learning = card(pool, user, "learning").await;
    let mature = card(pool, user, "mature").await;
    let known = card(pool, user, "known").await;
    let suspended = card(pool, user, "suspended").await;
    set(
        &api,
        mature,
        "UPDATE cards SET topic = 'culture' WHERE id = $1",
    )
    .await;
    set(
        &api,
        known,
        "UPDATE cards SET state = 'known' WHERE id = $1",
    )
    .await;
    set(
        &api,
        suspended,
        "UPDATE cards SET state = 'suspended' WHERE id = $1",
    )
    .await;

    let later = |days: i64| day_start(&api, days) + Duration::hours(1);
    let overdue = api.now() - Duration::days(1);
    memory(&api, learning, "read", 1, 1.0, overdue).await;
    // One minute before the next study day starts, and one minute after.
    memory(
        &api,
        learning,
        "listen",
        1,
        1.0,
        day_start(&api, 1) - Duration::minutes(1),
    )
    .await;
    memory(
        &api,
        mature,
        "read",
        3,
        30.0,
        day_start(&api, 1) + Duration::minutes(1),
    )
    .await;
    memory(&api, mature, "listen", 3, 30.0, later(13)).await;
    // Switched off, set aside and out of the two weeks: none of these is in the forecast.
    memory(&api, mature, "use", 3, 30.0, overdue).await;
    memory(&api, known, "read", 3, 30.0, overdue).await;
    memory(&api, known, "listen", 3, 30.0, later(14)).await;
    memory(&api, suspended, "read", 3, 30.0, overdue).await;

    // The first review of a memory is not counted; neither is one older than thirty days.
    review(&api, user, mature, "read", "again", later(-40)).await;
    review(&api, user, mature, "read", "again", later(-30)).await;
    for day in 1..=29 {
        let rating = if day <= 5 { "again" } else { "good" };
        review(&api, user, mature, "read", rating, later(-day)).await;
    }
    // A second review of a day is not counted.
    review(
        &api,
        user,
        mature,
        "read",
        "again",
        later(-10) + Duration::hours(1),
    )
    .await;

    let body = progress(&api, user).await;
    assert_eq!(body["retention_30d"], json!({"reviews": 29, "rate": null}));
    assert_eq!(body["weak_topics"], json!([]));

    // 17:00 UTC starts the next study day: just after it is today's first, just before it is
    // yesterday's second.
    review(
        &api,
        user,
        mature,
        "read",
        "again",
        day_start(&api, 0) - Duration::minutes(1),
    )
    .await;
    let undone = review(&api, user, mature, "read", "again", day_start(&api, 0)).await;
    undo(&api, user, mature, "read", undone, day_start(&api, 0)).await;
    review(
        &api,
        user,
        mature,
        "read",
        "hard",
        day_start(&api, 0) + Duration::seconds(1),
    )
    .await;

    let body = progress(&api, user).await;
    assert_eq!(
        body["states"],
        json!({"new": 1, "learning": 1, "review": 1, "known": 1, "suspended": 1})
    );
    let rate = 25.0 / 30.0;
    assert_eq!(body["retention_30d"], json!({"reviews": 30, "rate": rate}));
    assert_eq!(
        body["by_memory"],
        json!([
            {"memory": "read", "due_count": 1, "reviews_30d": 30, "rate": rate},
            {"memory": "listen", "due_count": 0, "reviews_30d": 0, "rate": null},
            {"memory": "use", "due_count": 0, "reviews_30d": 0, "rate": null},
        ])
    );
    assert_eq!(
        body["weak_topics"],
        json!([{"topic": "culture", "reviews": 30, "rate": rate}])
    );
    assert_eq!(due(&body), [2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(body["forecast"][0]["date"], json!(today(&api).to_string()));
    assert_eq!(
        body["forecast"][13]["date"],
        json!((today(&api) + Duration::days(13)).to_string())
    );
    assert_eq!(body["read_not_heard_count"], 0);
}

#[tokio::test]
async fn f07_r13_read_but_not_heard_is_counted_apart() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let pool = &api.db.pool;
    let word = card(pool, user, "environment").await;
    let other = card(pool, user, "harbour").await;
    let at = |days: i64| day_start(&api, days) + Duration::hours(1);
    for id in [word, other] {
        for memory in ["read", "listen"] {
            review(&api, user, id, memory, "again", at(-5)).await;
            review(&api, user, id, memory, "good", at(-4)).await;
        }
    }
    assert_eq!(progress(&api, user).await["read_not_heard_count"], 0);

    let missed = review(&api, user, word, "listen", "again", at(-2)).await;
    assert_eq!(progress(&api, user).await["read_not_heard_count"], 1);

    undo(&api, user, word, "listen", missed, at(-2)).await;
    assert_eq!(progress(&api, user).await["read_not_heard_count"], 0);

    review(&api, user, word, "listen", "again", at(-1)).await;
    set(
        &api,
        word,
        "UPDATE cards SET state = 'suspended' WHERE id = $1",
    )
    .await;
    assert_eq!(progress(&api, user).await["read_not_heard_count"], 0);
}

#[tokio::test]
async fn f07_r13_statistics_are_the_callers_own() {
    let api = Api::new().await;
    let (owner, other) = (Uuid::now_v7(), Uuid::now_v7());
    let pool = &api.db.pool;
    let word = card(pool, owner, "environment").await;
    let phrase = card(pool, owner, "raise awareness").await;
    set(
        &api,
        phrase,
        "UPDATE cards SET kind = 'collocation' WHERE id = $1",
    )
    .await;
    let gone = card(pool, owner, "harbour").await;
    set(
        &api,
        gone,
        "UPDATE cards SET deleted_at = now() WHERE id = $1",
    )
    .await;
    for id in [word, phrase, gone] {
        memory(&api, id, "read", 2, 2.0, api.now() - Duration::days(1)).await;
        review(&api, owner, id, "read", "good", day_start(&api, -3)).await;
        review(&api, owner, id, "read", "good", day_start(&api, -2)).await;
    }

    let own = progress(&api, owner).await;
    assert_eq!(own["states"]["learning"], 1);
    assert_eq!(own["retention_30d"]["reviews"], 1);
    assert_eq!(by_memory(&own, "read")["due_count"], 1);
    assert_eq!(due(&own)[0], 1);

    let body = progress(&api, other).await;
    assert_eq!(
        body["states"],
        json!({"new": 0, "learning": 0, "review": 0, "known": 0, "suspended": 0})
    );
    assert_eq!(body["retention_30d"], json!({"reviews": 0, "rate": null}));
    assert_eq!(by_memory(&body, "read")["due_count"], 0);
    assert_eq!(body["read_not_heard_count"], 0);
    assert_eq!(body["weak_topics"], json!([]));
    assert_eq!(due(&body), [0; 14]);
}
