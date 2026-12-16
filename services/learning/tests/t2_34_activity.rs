//! Batches of study spans and the minutes computed from them (F12-R02).

#![cfg(test)]

use crate::support;

use learning::store::activity::study_seconds;
use serde_json::{Value, json};
use support::Api;
use time::format_description::well_known::Rfc3339;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const PATH: &str = "/api/v1/activity";

fn at(time: OffsetDateTime) -> String {
    time.format(&Rfc3339).unwrap()
}

fn item(op_id: Uuid, device: &str, from: OffsetDateTime, to: OffsetDateTime) -> Value {
    json!({"op_id": op_id, "device": device, "from": at(from), "to": at(to), "kind": "dictation"})
}

async fn post(api: &Api, user: Uuid, items: Vec<Value>) -> support::Reply {
    api.post_as(
        user,
        PATH,
        &json!({"items": items}),
        Some(&Uuid::now_v7().to_string()),
    )
    .await
}

fn ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_activity_batch_answers_per_row() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let now = api.now();
    let m = |minutes: i64| now - Duration::minutes(minutes);
    let good: Vec<Uuid> = (0..3).map(|_| Uuid::now_v7()).collect();
    let future = Uuid::now_v7();
    let backwards = Uuid::now_v7();
    let long = Uuid::now_v7();
    let old = Uuid::now_v7();
    let items = vec![
        item(good[0], "phone", m(60), m(40)),
        item(good[1], "laptop", m(50), m(30)),
        item(
            future,
            "phone",
            now + Duration::minutes(5),
            now + Duration::minutes(10),
        ),
        item(backwards, "phone", m(10), m(20)),
        item(long, "phone", m(400), m(60)),
        item(
            old,
            "phone",
            now - Duration::days(36),
            now - Duration::days(36) + Duration::minutes(5),
        ),
        item(good[2], "phone", m(20), m(10)),
    ];
    let reply = post(&api, user, items).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(
        ids(&body["applied"]),
        good.iter().map(Uuid::to_string).collect::<Vec<_>>()
    );
    assert!(body["duplicates"].as_array().unwrap().is_empty());
    let rejected: Vec<(String, String)> = body["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["op_id"].as_str().unwrap().to_owned(),
                r["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        rejected,
        [
            (future.to_string(), "FUTURE_TIME".to_owned()),
            (backwards.to_string(), "INVALID_RANGE".to_owned()),
            (long.to_string(), "INVALID_RANGE".to_owned()),
            (old.to_string(), "INVALID_RANGE".to_owned()),
        ]
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM activity_intervals")
            .await,
        3
    );
    assert_eq!(
        api.db
            .count(
                "SELECT count(*) FROM outbox_events WHERE subject = 'learning.activity.recorded.v1'"
            )
            .await,
        3
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_activity_sent_twice_counts_once() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let now = api.now();
    let a = Uuid::now_v7();
    let b = Uuid::now_v7();
    let items = vec![
        item(
            a,
            "phone",
            now - Duration::minutes(30),
            now - Duration::minutes(20),
        ),
        item(
            b,
            "phone",
            now - Duration::minutes(20),
            now - Duration::minutes(10),
        ),
        item(
            a,
            "phone",
            now - Duration::minutes(30),
            now - Duration::minutes(20),
        ),
    ];
    let first = post(&api, user, items.clone()).await.json();
    assert_eq!(ids(&first["applied"]), [a.to_string(), b.to_string()]);
    assert_eq!(ids(&first["duplicates"]), [a.to_string()]);
    let second = post(&api, user, items).await.json();
    assert!(second["applied"].as_array().unwrap().is_empty());
    assert_eq!(second["duplicates"].as_array().unwrap().len(), 3);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM activity_intervals")
            .await,
        2
    );
    assert_eq!(api.db.count("SELECT count(*) FROM outbox_events").await, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_two_devices_at_once_count_as_one() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    let day = datetime!(2026-12-14 00:00 UTC);
    let end = day + Duration::days(1);
    let t = |minutes: i64| datetime!(2026-12-14 10:00 UTC) + Duration::minutes(minutes);
    let insert = |u: Uuid, device: &'static str, from: OffsetDateTime, to: OffsetDateTime| {
        let pool = api.db.pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
                 VALUES ($1, $2, $3, 'dictation', $4, $5, now())",
            )
            .bind(u)
            .bind(Uuid::now_v7())
            .bind(device)
            .bind(from)
            .bind(to)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    insert(user, "phone", t(0), t(20)).await;
    insert(user, "laptop", t(5), t(25)).await;
    insert(other, "phone", t(100), t(200)).await;
    assert_eq!(
        study_seconds(&api.db.pool, user, day, end).await.unwrap(),
        1500
    );
    assert_eq!(
        study_seconds(&api.db.pool, user, t(10), t(15))
            .await
            .unwrap(),
        300,
        "a period inside counts the cut part"
    );
    assert_eq!(
        study_seconds(&api.db.pool, user, t(20), end).await.unwrap(),
        300
    );

    let user2 = Uuid::now_v7();
    insert(user2, "phone", t(0), t(20)).await;
    insert(user2, "laptop", t(0), t(20)).await;
    assert_eq!(
        study_seconds(&api.db.pool, user2, day, end).await.unwrap(),
        1200
    );
    let user3 = Uuid::now_v7();
    insert(user3, "phone", t(0), t(10)).await;
    insert(user3, "phone", t(10), t(20)).await;
    assert_eq!(
        study_seconds(&api.db.pool, user3, day, end).await.unwrap(),
        1200
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_batch_is_one_transaction() {
    let api = Api::new().await;
    sqlx::query(
        "CREATE FUNCTION fail_third() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
         IF (SELECT count(*) FROM activity_intervals) >= 2 THEN RAISE EXCEPTION 'stop'; END IF; \
         RETURN NEW; END $$",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER fail_third BEFORE INSERT ON activity_intervals \
         FOR EACH ROW EXECUTE FUNCTION fail_third()",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    let now = api.now();
    let items: Vec<Value> = (0..3)
        .map(|i| {
            item(
                Uuid::now_v7(),
                "phone",
                now - Duration::minutes(60 - i * 10),
                now - Duration::minutes(55 - i * 10),
            )
        })
        .collect();
    let reply = post(&api, Uuid::now_v7(), items).await;
    assert_eq!(reply.status, 500);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM activity_intervals")
            .await,
        0
    );
    assert_eq!(api.db.count("SELECT count(*) FROM outbox_events").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_batch_size_and_shape() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let now = api.now();
    let one = |op: Uuid| {
        item(
            op,
            "phone",
            now - Duration::minutes(20),
            now - Duration::minutes(10),
        )
    };
    assert_eq!(post(&api, user, vec![]).await.status, 422);
    let many: Vec<Value> = (0..101).map(|_| one(Uuid::now_v7())).collect();
    assert_eq!(post(&api, user, many).await.status, 422);
    let hundred: Vec<Value> = (0..100).map(|_| one(Uuid::now_v7())).collect();
    assert_eq!(post(&api, user, hundred).await.status, 200);

    type Edit = Box<dyn Fn(&mut Value)>;
    let edits: Vec<Edit> = vec![
        Box::new(|v| v["kind"] = json!("Bad-Kind")),
        Box::new(|v| v["ref"] = json!({"type": "section"})),
        Box::new(|v| v["device"] = json!("d".repeat(101))),
        Box::new(|v| v["device"] = json!("")),
        Box::new(|v| v["user_id"] = json!(Uuid::now_v7())),
        Box::new(|v| v["from"] = json!("yesterday")),
    ];
    for edit in edits {
        let mut row = one(Uuid::now_v7());
        edit(&mut row);
        let reply = post(&api, user, vec![one(Uuid::now_v7()), row]).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
    }
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM activity_intervals")
            .await,
        100
    );

    let big = json!({"items": [{"pad": "x".repeat(70_000)}]});
    let reply = api
        .post_as(user, PATH, &big, Some(&Uuid::now_v7().to_string()))
        .await;
    assert_eq!(reply.status, 413);
    let no_key = api
        .post_as(user, PATH, &json!({"items": [one(Uuid::now_v7())]}), None)
        .await;
    assert_eq!(no_key.status, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_activity_event_has_no_ref_or_text() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let now = api.now();
    let mut row = item(
        Uuid::now_v7(),
        "phone",
        now - Duration::minutes(20),
        now - Duration::minutes(10),
    );
    row["ref"] = json!({"type": "section", "id": Uuid::now_v7()});
    assert_eq!(post(&api, user, vec![row]).await.status, 200);
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE subject = 'learning.activity.recorded.v1'",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    let mut keys: Vec<&String> = payload.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["device", "from", "kind", "to", "user_id"]);
    assert_eq!(payload["user_id"], json!(user));
    let header_user: Uuid = sqlx::query_scalar(
        "SELECT user_id FROM outbox_events WHERE subject = 'learning.activity.recorded.v1'",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(header_user, user);
}
