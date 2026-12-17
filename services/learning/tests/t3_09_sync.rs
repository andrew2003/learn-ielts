//! Reviews sent by a device, also ones made offline (F07-R03, F07-R10, F13-R01).

use std::collections::BTreeSet;

use learning::vocab::schedule::{LogEntry, Op, local_date, replay};
use learning::vocab::{Game, Rating};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::cards::{api, errors, key, post};
use crate::support::vocab::card;
use crate::support::{Api, Reply};

const SYNC: &str = "/api/v1/sync/reviews";

fn instant(api: &Api) -> OffsetDateTime {
    let now = api.now();
    now.replace_nanosecond(now.nanosecond() / 1000 * 1000)
        .unwrap()
}

fn text_of(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap()
}

fn review(card_id: Uuid, memory: &str, rating: &str, at: OffsetDateTime) -> Value {
    json!({
        "op_id": Uuid::now_v7(),
        "card_id": card_id,
        "memory": memory,
        "game": "flashcard",
        "rating": rating,
        "elapsed_ms": 1500,
        "reviewed_at": text_of(at),
    })
}

fn undo(of: &Value, at: OffsetDateTime) -> Value {
    json!({"op_id": Uuid::now_v7(), "undo_op_id": of["op_id"], "reviewed_at": text_of(at)})
}

async fn send(api: &Api, user: Uuid, items: &[Value]) -> Reply {
    post(api, user, SYNC, &json!({"items": items})).await
}

async fn sent(api: &Api, user: Uuid, items: &[Value]) -> Value {
    let reply = send(api, user, items).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn ids(items: &[Value]) -> Vec<Value> {
    items.iter().map(|item| item["op_id"].clone()).collect()
}

async fn rows(api: &Api, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM reviews WHERE user_id = $1")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

/// `(reps, due_at)` as stored.
async fn memory(api: &Api, card_id: Uuid, memory: &str) -> (i32, Option<OffsetDateTime>) {
    sqlx::query_as("SELECT reps, due_at FROM card_memories WHERE card_id = $1 AND memory = $2")
        .bind(card_id)
        .bind(memory)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

fn entry(item: &Value, rating: Rating) -> LogEntry {
    let at = OffsetDateTime::parse(item["reviewed_at"].as_str().unwrap(), &Rfc3339).unwrap();
    LogEntry {
        op_id: item["op_id"].as_str().unwrap().parse().unwrap(),
        reviewed_at: at,
        local_date: local_date(at),
        op: Op::Review {
            game: Game::Flashcard,
            rating,
        },
    }
}

#[tokio::test]
async fn f13_r01_two_devices_keep_every_review() {
    let api = api().await;
    let user = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    let now = instant(&api);
    let ago = |days: i64| now - Duration::days(days);

    // Device B was online; device A sends older reviews afterwards.
    let b = [
        review(id, "read", "good", ago(9)),
        review(id, "read", "again", ago(2)),
    ];
    let a = [
        review(id, "read", "easy", ago(12)),
        review(id, "read", "hard", ago(5)),
    ];
    assert_eq!(sent(&api, user, &b).await["applied"], json!(ids(&b)));
    let last = sent(&api, user, &a).await;
    assert_eq!(last["applied"], json!(ids(&a)));
    assert_eq!(rows(&api, user).await, 4);

    let all = [
        entry(&a[0], Rating::Easy),
        entry(&b[0], Rating::Good),
        entry(&a[1], Rating::Hard),
        entry(&b[1], Rating::Again),
    ];
    let expected = replay(&all).unwrap().unwrap();
    assert_eq!(memory(&api, id, "read").await, (4, Some(expected.due_at)));
    assert_eq!(
        last["states"],
        json!([{"card_id": id, "memory": "read", "due_at": text_of(expected.due_at)}])
    );

    // Two devices at the same moment: neither is lost.
    let first = [review(id, "listen", "good", ago(3))];
    let second = [review(id, "listen", "good", ago(1))];
    let (one, two) = tokio::join!(send(&api, user, &first), send(&api, user, &second));
    assert_eq!((one.status, two.status), (200, 200));
    let both = [
        entry(&first[0], Rating::Good),
        entry(&second[0], Rating::Good),
    ];
    let expected = replay(&both).unwrap().unwrap();
    assert_eq!(memory(&api, id, "listen").await, (2, Some(expected.due_at)));
}

#[tokio::test]
async fn f13_r01_a_repeated_batch_changes_nothing() {
    let api = api().await;
    let user = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    let at = instant(&api);
    let body = json!({"items": [
        review(id, "read", "good", at),
        review(id, "listen", "good", at),
    ]});
    let ops = ids(body["items"].as_array().unwrap());

    let used = key();
    let first = api.post_as(user, SYNC, &body, Some(&used)).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let replayed = api.post_as(user, SYNC, &body, Some(&used)).await;
    assert_eq!(
        replayed.header("Idempotent-Replayed").as_deref(),
        Some("true")
    );
    assert_eq!(replayed.json(), first.json());

    let again = post(&api, user, SYNC, &body).await.json();
    assert_eq!(again["applied"], json!([]));
    assert_eq!(again["duplicates"], json!(ops));
    assert_eq!(again["rejected"], json!([]));
    assert_eq!(rows(&api, user).await, 2);

    let other = json!({"items": [review(id, "use", "good", at)]});
    let (one, two) = tokio::join!(
        post(&api, user, SYNC, &other),
        post(&api, user, SYNC, &other)
    );
    assert_eq!((one.status, two.status), (200, 200));
    let applied = one.json()["applied"].as_array().unwrap().len()
        + two.json()["applied"].as_array().unwrap().len();
    assert_eq!(applied, 1);
    assert_eq!(rows(&api, user).await, 3);
}

#[tokio::test]
async fn f07_r03_sync_answers_each_item() {
    let api = api().await;
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    let theirs = card(&api.db.pool, other, "curator").await;
    let now = instant(&api);

    let good = review(id, "read", "good", now);
    let taken_back = review(id, "listen", "good", now);
    let items = [
        good.clone(),
        review(id, "read", "good", now + Duration::minutes(5)),
        review(Uuid::now_v7(), "read", "good", now),
        review(theirs, "read", "good", now),
        taken_back.clone(),
        undo(&taken_back, now),
        json!({"op_id": Uuid::now_v7(), "undo_op_id": Uuid::now_v7(), "reviewed_at": text_of(now)}),
    ];
    let answer = sent(&api, user, &items).await;

    let op = |index: usize| items[index]["op_id"].clone();
    assert_eq!(answer["applied"], json!([op(0), op(4), op(5)]));
    assert_eq!(answer["duplicates"], json!([]));
    assert_eq!(
        answer["rejected"],
        json!([
            {"op_id": op(1), "code": "FUTURE_TIME"},
            {"op_id": op(2), "code": "UNKNOWN_CARD"},
            {"op_id": op(3), "code": "UNKNOWN_CARD"},
            {"op_id": op(6), "code": "UNKNOWN_OP"},
        ])
    );
    // The memory whose only review was taken back has no date and is left out.
    let states: BTreeSet<&str> = answer["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["memory"].as_str().unwrap())
        .collect();
    assert_eq!(states, BTreeSet::from(["read"]));
    assert_eq!(memory(&api, id, "listen").await, (0, None));

    assert_eq!(memory(&api, theirs, "read").await, (0, None));
    assert_eq!(rows(&api, other).await, 0);
}

#[tokio::test]
async fn f07_r03_sync_takes_500_items_and_refuses_more() {
    let api = api().await;
    let user = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    let at = instant(&api) - Duration::days(1);

    let many: Vec<Value> = (0..500)
        .map(|number| review(id, "read", "good", at + Duration::seconds(number)))
        .collect();
    let answer = sent(&api, user, &many).await;
    assert_eq!(answer["applied"].as_array().unwrap().len(), 500);

    let mut more = many.clone();
    more.push(review(id, "read", "good", at));
    let refused = send(&api, user, &more).await;
    assert_eq!(
        errors(&refused),
        [("items".to_owned(), "TOO_MANY".to_owned())]
    );
    let empty = send(&api, user, &[]).await;
    assert_eq!(
        errors(&empty),
        [("items".to_owned(), "REQUIRED".to_owned())]
    );

    let mut padded = many.clone();
    padded[0]["note"] = json!("x".repeat(256 * 1024));
    assert_eq!(send(&api, user, &padded).await.status, 413);

    let mut unknown = vec![
        review(id, "listen", "good", at),
        review(id, "listen", "good", at),
    ];
    unknown[0]["user_id"] = json!(Uuid::now_v7());
    unknown[1]["rating"] = json!(3);
    unknown[1]["elapsed_ms"] = json!(-1);
    unknown[1].as_object_mut().unwrap().remove("game");
    assert_eq!(
        errors(&send(&api, user, &unknown).await),
        [
            ("items[0].user_id".to_owned(), "UNKNOWN_FIELD".to_owned()),
            ("items[1].game".to_owned(), "REQUIRED".to_owned()),
            ("items[1].rating".to_owned(), "INVALID".to_owned()),
            ("items[1].elapsed_ms".to_owned(), "INVALID".to_owned()),
        ]
    );
    assert_eq!(rows(&api, user).await, 500, "nothing was written");

    // A device that was asleep on a card reports more than the column holds.
    let mut slow = review(id, "listen", "good", at);
    slow["elapsed_ms"] = json!(u64::MAX);
    assert_eq!(
        sent(&api, user, &[slow]).await["applied"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let stored: i32 = sqlx::query_scalar(
        "SELECT elapsed_ms FROM reviews WHERE user_id = $1 AND memory = 'listen'",
    )
    .bind(user)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(stored, i32::MAX);

    let body = json!({"items": [review(id, "read", "good", at)]});
    let reply = api.post_as(user, SYNC, &body, None).await;
    assert_eq!(
        (reply.status, reply.code().as_str()),
        (400, "IDEMPOTENCY_KEY_REQUIRED")
    );
}

#[tokio::test]
async fn f07_r03_sync_is_not_locked_by_an_exam() {
    let api = api().await;
    let user = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    api.practice.open_exam(&[Uuid::now_v7()]);

    let answer = sent(&api, user, &[review(id, "read", "good", instant(&api))]).await;
    assert_eq!(answer["applied"].as_array().unwrap().len(), 1);
}
