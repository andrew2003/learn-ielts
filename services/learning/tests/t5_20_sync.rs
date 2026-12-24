//! Offline changes: the device clock, the push of card and grammar ops, and the change feed
//! (F13-R01, F13-R03, F13-R07).

use learning::store::grammar::{self, PutMastery};
use learning::store::reviews::{self, Item, NewReview};
use learning::vocab::{Game, Memory, Rating};
use serde_json::{Value, json};
use sqlx::Row;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::cards::{CARDS, api, errors, key, make, patch, path, post, read, word};
use crate::support::grammar_sessions::{self as sessions, TOPIC};
use crate::support::vocab::card;
use crate::support::{Api, Reply};

const CHANGES: &str = "/api/v1/sync/changes";
const REVIEWS: &str = "/api/v1/sync/reviews";

/// A study day well inside itself: 10:00 in Vietnam.
const MORNING: &str = "2027-03-10T03:00:00Z";

fn instant(api: &Api) -> OffsetDateTime {
    let now = api.now();
    now.replace_nanosecond(now.nanosecond() / 1000 * 1000)
        .unwrap()
}

fn text_of(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap()
}

fn at(text: &str) -> OffsetDateTime {
    OffsetDateTime::parse(text, &Rfc3339).unwrap()
}

fn review(card_id: Uuid, rating: &str, at: OffsetDateTime) -> Value {
    json!({
        "op_id": Uuid::now_v7(),
        "card_id": card_id,
        "memory": "read",
        "game": "flashcard",
        "rating": rating,
        "elapsed_ms": 900,
        "reviewed_at": text_of(at),
    })
}

fn create(card_id: Uuid, headword: &str, when: OffsetDateTime) -> Value {
    json!({
        "op": "card_create",
        "op_id": Uuid::now_v7(),
        "at": text_of(when),
        "card_id": card_id,
        "card": {"headword": headword},
    })
}

fn edit(card_id: impl serde::Serialize, edits: Value, when: OffsetDateTime) -> Value {
    json!({
        "op": "card_edit",
        "op_id": Uuid::now_v7(),
        "at": text_of(when),
        "card_id": card_id,
        "edits": edits,
    })
}

fn note(base_revision: i32, value: &str) -> Value {
    json!([{"field": "note", "base_revision": base_revision, "value": value}])
}

fn delete(card_id: impl serde::Serialize, base_revision: i64, when: OffsetDateTime) -> Value {
    json!({
        "op": "card_delete",
        "op_id": Uuid::now_v7(),
        "at": text_of(when),
        "card_id": card_id,
        "base_revision": base_revision,
    })
}

fn answer(exercise_id: Uuid, value: Value, when: OffsetDateTime) -> Value {
    json!({
        "op": "grammar_answer",
        "op_id": Uuid::now_v7(),
        "at": text_of(when),
        "exercise_id": exercise_id,
        "value": value,
    })
}

async fn send(api: &Api, user: Uuid, ops: &[Value]) -> Reply {
    post(api, user, CHANGES, &json!({"ops": ops})).await
}

async fn push(api: &Api, user: Uuid, ops: &[Value]) -> Value {
    let reply = send(api, user, ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn ids(ops: &[Value]) -> Vec<Value> {
    ops.iter().map(|op| op["op_id"].clone()).collect()
}

fn rejected(op: &Value, code: &str) -> Value {
    json!({"op_id": op["op_id"], "code": code})
}

async fn changes(api: &Api, user: Uuid, query: &str) -> Value {
    let reply = api.get_as(user, &format!("{CHANGES}{query}")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// The ids of the cards of a page of changes, in order.
fn changed_ids(page: &Value) -> Vec<String> {
    page["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            let id = if change["kind"] == "card_deleted" {
                &change["card_id"]
            } else {
                &change["card"]["id"]
            };
            id.as_str().unwrap().to_owned()
        })
        .collect()
}

fn id_of(card: &Value) -> Uuid {
    card["id"].as_str().unwrap().parse().unwrap()
}

async fn count_of(api: &Api, sql: &'static str, user: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn due_of(api: &Api, card_id: Uuid) -> OffsetDateTime {
    sqlx::query_scalar("SELECT due_at FROM card_memories WHERE card_id = $1 AND memory = 'read'")
        .bind(card_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f13_r01_a_clock_one_day_ahead_keeps_the_schedule() {
    let api = api().await;
    api.clock.set(at(MORNING));
    let user = Uuid::now_v7();
    let right = card(&api.db.pool, user, "curator").await;
    let ahead = card(&api.db.pool, user, "itinerary").await;
    let near = card(&api.db.pool, user, "venue").await;
    let now = instant(&api);
    let when = now - Duration::hours(1);
    let day = Duration::days(1);

    let honest = review(right, "good", when);
    let reply = post(&api, user, REVIEWS, &json!({"items": [honest]})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());

    let shifted = review(ahead, "good", when + day);
    let body = json!({"sent_at": text_of(now + day), "items": [shifted]});
    let reply = post(&api, user, REVIEWS, &body).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["applied"], json!([shifted["op_id"]]));
    assert_eq!(due_of(&api, ahead).await, due_of(&api, right).await);

    let row = sqlx::query(
        "SELECT reviewed_at, device_at, local_date FROM reviews WHERE user_id = $1 AND card_id = $2",
    )
    .bind(user)
    .bind(ahead)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(row.get::<OffsetDateTime, _>("reviewed_at"), when);
    assert_eq!(
        row.get::<Option<OffsetDateTime>, _>("device_at"),
        Some(when + day)
    );
    assert_eq!(
        row.get::<time::Date, _>("local_date"),
        learning::vocab::schedule::local_date(when)
    );

    // The same op with another skew is the same op.
    let again = json!({"sent_at": text_of(now + Duration::days(3)), "items": [shifted]});
    let reply = post(&api, user, REVIEWS, &again).await;
    assert_eq!(reply.json()["duplicates"], json!([shifted["op_id"]]));
    assert_eq!(due_of(&api, ahead).await, due_of(&api, right).await);

    // Without the device clock a time of tomorrow is a time of tomorrow.
    let blind = review(near, "good", when + day);
    let reply = post(&api, user, REVIEWS, &json!({"items": [blind]})).await;
    assert_eq!(
        reply.json()["rejected"],
        json!([rejected(&blind, "FUTURE_TIME")])
    );

    // A clock that is off by less than two minutes is left alone.
    let close = review(near, "good", when);
    let body = json!({"sent_at": text_of(now + Duration::seconds(110)), "items": [close]});
    post(&api, user, REVIEWS, &body).await;
    let kept: (OffsetDateTime, Option<OffsetDateTime>) =
        sqlx::query_as("SELECT reviewed_at, device_at FROM reviews WHERE card_id = $1")
            .bind(near)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(kept, (when, None));

    // A slow clock is corrected too.
    let slow = review(near, "good", when - day * 2);
    let body = json!({"sent_at": text_of(now - day * 2), "items": [slow]});
    post(&api, user, REVIEWS, &body).await;
    let moved: OffsetDateTime =
        sqlx::query_scalar("SELECT reviewed_at FROM reviews WHERE op_id = $1::uuid")
            .bind(slow["op_id"].as_str().unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(moved, when);

    let reply = post(
        &api,
        user,
        REVIEWS,
        &json!({"sent_at": "yesterday", "items": [review(near, "good", when)]}),
    )
    .await;
    assert_eq!(
        errors(&reply),
        [("sent_at".to_owned(), "INVALID".to_owned())]
    );
}

#[tokio::test]
async fn f13_r01_a_send_again_with_the_same_key_and_a_new_clock_is_the_same_call() {
    let api = api().await;
    let user = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    let now = instant(&api);
    let mut body = json!({"sent_at": text_of(now), "items": [review(id, "good", now)]});

    let used = key();
    let first = api.post_as(user, REVIEWS, &body, Some(&used)).await;
    assert_eq!(first.status, 200, "{}", first.text());
    body["sent_at"] = json!(text_of(now + Duration::seconds(5)));
    let again = api.post_as(user, REVIEWS, &body, Some(&used)).await;
    assert_eq!(
        again.header("Idempotent-Replayed").as_deref(),
        Some("true"),
        "{}",
        again.text()
    );
    assert_eq!(again.json(), first.json());

    let mut push_body =
        json!({"sent_at": text_of(now), "ops": [create(Uuid::now_v7(), "venue", now)]});
    let used = key();
    let first = api.post_as(user, CHANGES, &push_body, Some(&used)).await;
    assert_eq!(first.status, 200, "{}", first.text());
    push_body["sent_at"] = json!(text_of(now + Duration::seconds(5)));
    let again = api.post_as(user, CHANGES, &push_body, Some(&used)).await;
    assert_eq!(again.header("Idempotent-Replayed").as_deref(), Some("true"));
    assert_eq!(again.json(), first.json());

    push_body["ops"] = json!([create(Uuid::now_v7(), "atrium", now)]);
    let other = api.post_as(user, CHANGES, &push_body, Some(&used)).await;
    assert_eq!(other.status, 422);
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
}

#[tokio::test]
async fn f13_r01_the_same_batch_twice_applies_once() {
    let api = api().await;
    let user = Uuid::now_v7();
    let held = word(&api, user, "curator").await;
    let other = word(&api, user, "itinerary").await;
    let edited = patch(&api, user, &path(&other), &json!({"ops": note(0, "web")})).await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    let now = instant(&api);
    let offline = Uuid::now_v7();
    let ops = [
        create(offline, "curator", now),
        edit(id_of(&other), note(0, "phone"), now),
        create(Uuid::now_v7(), "venue", now),
    ];

    let first = push(&api, user, &ops).await;
    assert_eq!(first["applied"], json!(ids(&ops)));
    assert_eq!(first["duplicates"], json!([]));
    assert_eq!(first["rejected"], json!([]));
    assert_eq!(
        first["merged"],
        json!([{"op_id": ops[0]["op_id"], "card_id": offline, "merged_into": held["id"]}])
    );
    assert_eq!(
        first["conflicts"],
        json!([{
            "op_id": ops[1]["op_id"],
            "card_id": other["id"],
            "kind": "field",
            "fields": [{"field": "note", "current_revision": 1}],
        }])
    );
    let revisions = count_of(
        &api,
        "SELECT sum(revision)::bigint FROM cards WHERE user_id = $1",
        user,
    );
    let before = revisions.await;

    let second = push(&api, user, &ops).await;
    assert_eq!(second["applied"], json!([]));
    assert_eq!(second["duplicates"], json!(ids(&ops)));
    assert_eq!(second["rejected"], json!([]));
    assert_eq!(second["merged"], first["merged"]);
    assert_eq!(second["conflicts"], first["conflicts"]);
    assert_eq!(
        count_of(
            &api,
            "SELECT sum(revision)::bigint FROM cards WHERE user_id = $1",
            user
        )
        .await,
        before
    );
    assert_eq!(
        count_of(&api, "SELECT count(*) FROM cards WHERE user_id = $1", user).await,
        3
    );

    // The same op twice in one call is listed once.
    let twice = create(Uuid::now_v7(), "atrium", now);
    let answer = push(&api, user, &[twice.clone(), twice.clone()]).await;
    assert_eq!(answer["applied"], json!([twice["op_id"]]));
    assert_eq!(answer["duplicates"], json!([]));

    // Two sends at once: each op is applied by exactly one of them.
    let racing = [
        create(Uuid::now_v7(), "lantern", now),
        create(Uuid::now_v7(), "harbour", now),
    ];
    let (one, two) = tokio::join!(push(&api, user, &racing), push(&api, user, &racing));
    for id in ids(&racing) {
        let applied = [&one, &two]
            .iter()
            .filter(|answer| answer["applied"].as_array().unwrap().contains(&id))
            .count();
        let duplicated = [&one, &two]
            .iter()
            .filter(|answer| answer["duplicates"].as_array().unwrap().contains(&id))
            .count();
        assert_eq!((applied, duplicated), (1, 1), "{one} {two}");
    }
}

#[tokio::test]
async fn f13_r01_create_merge_then_edit_and_delete_by_alias() {
    let api = api().await;
    let user = Uuid::now_v7();
    let now = instant(&api);

    // A word the learner does not have yet takes the id of the device.
    let fresh = Uuid::now_v7();
    let answer = push(&api, user, &[create(fresh, "venue", now)]).await;
    assert_eq!(answer["merged"], json!([]));
    let made = read(&api, user, &json!({"id": fresh})).await;
    assert_eq!(made["revision"], 1);
    assert!(
        made["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|field| field["revision"] == 0)
    );

    let held = word(&api, user, "curator").await;
    let offline = Uuid::now_v7();
    let answer = push(&api, user, &[create(offline, "curator", now)]).await;
    assert_eq!(answer["merged"][0]["merged_into"], held["id"]);
    assert_eq!(
        api.get_as(user, &format!("{CARDS}/{offline}")).await.status,
        404
    );

    let answer = push(&api, user, &[edit(offline, note(0, "from the phone"), now)]).await;
    assert_eq!(answer["rejected"], json!([]));
    assert_eq!(answer["conflicts"], json!([]));
    assert_eq!(read(&api, user, &held).await["note"], "from the phone");

    let gone = delete(offline, 1, now);
    let answer = push(&api, user, std::slice::from_ref(&gone)).await;
    assert_eq!(answer["applied"], json!([gone["op_id"]]));
    assert_eq!(answer["conflicts"], json!([]));
    assert_eq!(read(&api, user, &held).await["note"], "from the phone");

    // An id that a record already uses, or that is not version 7, is refused.
    let taken = [
        create(offline, "harbour", now),
        create(fresh, "lantern", now),
        create(Uuid::from_u128(1), "atrium", now),
    ];
    let answer = push(&api, user, &taken).await;
    assert_eq!(
        answer["rejected"],
        json!([
            rejected(&taken[0], "INVALID"),
            rejected(&taken[1], "INVALID"),
            rejected(&taken[2], "INVALID"),
        ])
    );
}

#[tokio::test]
async fn f13_r01_a_review_of_a_merged_card_goes_to_the_card_it_became() {
    let api = api().await;
    api.clock.set(at(MORNING));
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    let held = id_of(&word(&api, user, "curator").await);
    let twin = id_of(&word(&api, user, "itinerary").await);
    let when = instant(&api) - Duration::hours(1);
    let offline = Uuid::now_v7();
    let made = create(offline, "curator", when);
    let first = review(offline, "good", when);

    // The device sends the review before the card it belongs to.
    let body = json!({"items": [first]});
    let early = post(&api, user, REVIEWS, &body).await;
    assert_eq!(
        early.json()["rejected"],
        json!([rejected(&first, "UNKNOWN_CARD")])
    );

    let answer = push(&api, user, &[made]).await;
    assert_eq!(answer["merged"][0]["merged_into"], json!(held));
    let undone = review(offline, "again", when + Duration::minutes(1));
    let undo = json!({
        "op_id": Uuid::now_v7(),
        "undo_op_id": undone["op_id"],
        "reviewed_at": text_of(when + Duration::minutes(2)),
    });
    let direct = review(twin, "good", when);
    let items = [first.clone(), undone, undo, direct];
    let reply = post(&api, user, REVIEWS, &json!({"items": items})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let reply = reply.json();
    assert_eq!(reply["applied"], json!(ids(&items)), "{reply}");
    assert_eq!(reply["rejected"], json!([]));
    let mut named: Vec<Value> = reply["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["card_id"].clone())
        .collect();
    named.sort_by_key(Value::to_string);
    let mut wanted = vec![json!(held), json!(twin)];
    wanted.sort_by_key(Value::to_string);
    assert_eq!(named, wanted);
    assert_eq!(due_of(&api, held).await, due_of(&api, twin).await);

    let due = due_of(&api, held).await;
    let again = post(&api, user, REVIEWS, &body).await.json();
    assert_eq!(again["duplicates"], json!([first["op_id"]]), "{again}");
    assert_eq!(again["states"][0]["card_id"], json!(held));
    assert_eq!(due_of(&api, held).await, due);

    // The id means nothing to anyone else.
    let foreign = review(offline, "good", when);
    let reply = post(&api, other, REVIEWS, &json!({"items": [foreign]})).await;
    assert_eq!(
        reply.json()["rejected"],
        json!([rejected(&foreign, "UNKNOWN_CARD")])
    );
}

#[tokio::test]
async fn f13_r01_a_send_time_that_does_not_fit_the_times_fails_nothing() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let id = card(&api.db.pool, user, "curator").await;
    let when = instant(api) - Duration::hours(1);
    for sent_at in ["9999-12-31T00:00:00Z", "0000-01-01T00:00:00Z"] {
        let far = review(id, "good", when);
        let body = json!({"sent_at": sent_at, "items": [far]});
        let reply = post(api, user, REVIEWS, &body).await;
        assert_eq!(reply.status, 200, "{sent_at}: {}", reply.text());

        let body = json!({"sent_at": sent_at, "ops": [
            create(Uuid::now_v7(), "venue", when),
            topic.right(0, when),
        ]});
        let reply = post(api, user, CHANGES, &body).await;
        assert_eq!(reply.status, 200, "{sent_at}: {}", reply.text());
    }
}

#[tokio::test]
async fn f13_r01_delete_against_edit_keeps_the_edit() {
    let api = api().await;
    let user = Uuid::now_v7();
    let now = instant(&api);

    // Deleted here, edited offline.
    let first = word(&api, user, "curator").await;
    let gone =
        crate::support::cards::delete(&api, user, &format!("{}?revision=1", path(&first))).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    let op = edit(id_of(&first), note(0, "kept"), now);
    let answer = push(&api, user, std::slice::from_ref(&op)).await;
    assert_eq!(answer["applied"], json!([op["op_id"]]));
    assert_eq!(
        answer["conflicts"],
        json!([{"op_id": op["op_id"], "card_id": first["id"], "kind": "deleted_but_edited", "fields": []}])
    );
    assert_eq!(read(&api, user, &first).await["note"], "kept");

    // Edited here, deleted offline.
    let second = word(&api, user, "itinerary").await;
    patch(&api, user, &path(&second), &json!({"ops": note(0, "web")})).await;
    let op = delete(id_of(&second), 1, now);
    let answer = push(&api, user, std::slice::from_ref(&op)).await;
    assert_eq!(answer["applied"], json!([op["op_id"]]));
    assert_eq!(
        answer["conflicts"],
        json!([{"op_id": op["op_id"], "card_id": second["id"], "kind": "deleted_but_edited", "fields": []}])
    );
    assert_eq!(read(&api, user, &second).await["note"], "web");

    // With the current revision the delete goes through, and twice is once.
    let op = delete(id_of(&second), 2, now);
    let answer = push(&api, user, &[op, delete(id_of(&second), 2, now)]).await;
    assert_eq!(answer["conflicts"], json!([]));
    assert_eq!(answer["applied"].as_array().unwrap().len(), 2);
    assert_eq!(api.get_as(user, &path(&second)).await.status, 404);

    // Another card took the meaning meanwhile: the old one stays deleted.
    let third = make(
        &api,
        user,
        json!({"headword": "venue", "meaning_en": "a place"}),
    )
    .await;
    crate::support::cards::delete(&api, user, &format!("{}?revision=1", path(&third))).await;
    let newer = make(
        &api,
        user,
        json!({"headword": "venue", "meaning_en": "a place"}),
    )
    .await;
    let op = edit(id_of(&third), note(0, "lost?"), now);
    let answer = push(&api, user, std::slice::from_ref(&op)).await;
    assert_eq!(answer["applied"], json!([op["op_id"]]));
    assert_eq!(
        answer["conflicts"],
        json!([{
            "op_id": op["op_id"],
            "card_id": third["id"],
            "kind": "deleted_but_edited",
            "fields": [{"field": "note", "current_revision": 0}],
        }])
    );
    assert_eq!(api.get_as(user, &path(&third)).await.status, 404);
    assert_eq!(read(&api, user, &newer).await["note"], Value::Null);
}

#[tokio::test]
async fn f13_r01_field_edits_merge() {
    let api = api().await;
    let user = Uuid::now_v7();
    let held = word(&api, user, "curator").await;
    let now = instant(&api);
    let id = id_of(&held);
    let laptop = edit(id, note(0, "laptop note"), now);
    let phone = edit(
        id,
        json!([
            {"field": "topic", "base_revision": 0, "value": "arts_media"},
            {"field": "note", "base_revision": 0, "value": "phone note"},
        ]),
        now,
    );
    push(&api, user, std::slice::from_ref(&laptop)).await;
    let answer = push(&api, user, std::slice::from_ref(&phone)).await;
    assert_eq!(answer["applied"], json!([phone["op_id"]]));
    assert_eq!(
        answer["conflicts"][0]["fields"],
        json!([{"field": "note", "current_revision": 1}])
    );
    assert_eq!(answer["conflicts"][0]["kind"], "field");
    let after = read(&api, user, &held).await;
    assert_eq!(after["note"], "laptop note");
    assert_eq!(after["topic"], "arts_media");
    assert_eq!(after["revision"], 3);
}

#[tokio::test]
async fn f13_r01_other_users_ids_are_not_found() {
    let api = api().await;
    let owner = Uuid::now_v7();
    let stranger = Uuid::now_v7();
    let now = instant(&api);
    let held = word(&api, owner, "curator").await;
    let alias = Uuid::now_v7();
    push(&api, owner, &[create(alias, "curator", now)]).await;
    let deck = crate::support::cards::deck(&api, Some(owner)).await;

    let mut with_deck = create(Uuid::now_v7(), "venue", now);
    with_deck["card"]["deck_id"] = json!(deck);
    let ops = [
        edit(id_of(&held), note(0, "mine now"), now),
        delete(id_of(&held), 1, now),
        edit(alias, note(0, "mine now"), now),
        create(id_of(&held), "venue", now),
        with_deck,
        answer(Uuid::now_v7(), json!("x"), now),
    ];
    let reply = push(&api, stranger, &ops).await;
    assert_eq!(
        reply["rejected"],
        json!([
            rejected(&ops[0], "NOT_FOUND"),
            rejected(&ops[1], "NOT_FOUND"),
            rejected(&ops[2], "NOT_FOUND"),
            rejected(&ops[3], "INVALID"),
            rejected(&ops[4], "NOT_FOUND"),
            rejected(&ops[5], "NOT_FOUND"),
        ])
    );
    assert_eq!(read(&api, owner, &held).await["note"], Value::Null);

    // An op id of another learner is free for this one.
    let same = create(Uuid::now_v7(), "lantern", now);
    push(&api, owner, std::slice::from_ref(&same)).await;
    let mut mine = create(Uuid::now_v7(), "harbour", now);
    mine["op_id"] = same["op_id"].clone();
    assert_eq!(
        push(&api, stranger, std::slice::from_ref(&mine)).await["applied"],
        json!([mine["op_id"]])
    );

    let owners = changes(&api, owner, "").await;
    let cursor = owners["next"].as_str().unwrap();
    let theirs = changes(&api, stranger, &format!("?since={cursor}")).await;
    assert_eq!(theirs["changes"], json!([]));
    let all = changes(&api, stranger, "").await;
    assert_eq!(changed_ids(&all), [mine["card_id"].as_str().unwrap()]);
}

#[tokio::test]
async fn f13_r01_future_time_is_rejected_and_may_be_resent() {
    let api = api().await;
    let user = Uuid::now_v7();
    let now = instant(&api);
    let id = Uuid::now_v7();
    let early = create(id, "curator", now + Duration::minutes(10));
    let answer = push(&api, user, std::slice::from_ref(&early)).await;
    assert_eq!(answer["rejected"], json!([rejected(&early, "FUTURE_TIME")]));
    assert_eq!(api.get_as(user, &format!("{CARDS}/{id}")).await.status, 404);

    api.clock.advance(11 * 60);
    let answer = push(&api, user, std::slice::from_ref(&early)).await;
    assert_eq!(answer["applied"], json!([early["op_id"]]));

    // With the device clock the same skew is corrected.
    let later = instant(&api) + Duration::days(1);
    let body = json!({"sent_at": text_of(later), "ops": [create(Uuid::now_v7(), "venue", later)]});
    let reply = post(&api, user, CHANGES, &body).await;
    assert_eq!(reply.json()["rejected"], json!([]), "{}", reply.text());
}

#[tokio::test]
async fn f13_r01_a_bad_call_is_refused_and_a_bad_op_alone() {
    let api = api().await;
    let user = Uuid::now_v7();
    let now = instant(&api);
    let good = create(Uuid::now_v7(), "curator", now);

    let field = |reply: &Reply| errors(reply)[0].0.clone();
    let empty = post(&api, user, CHANGES, &json!({"ops": []})).await;
    assert_eq!(field(&empty), "ops");
    let many: Vec<Value> = (0..201)
        .map(|_| create(Uuid::now_v7(), "curator", now))
        .collect();
    assert_eq!(field(&send(&api, user, &many).await), "ops");
    let mut unnamed = good.clone();
    unnamed["op_id"] = json!("not an id");
    assert_eq!(
        field(&send(&api, user, &[good.clone(), unnamed]).await),
        "ops[1].op_id"
    );
    let mut unknown = good.clone();
    unknown["op"] = json!("card_burn");
    assert_eq!(field(&send(&api, user, &[unknown]).await), "ops[0].op");
    assert_eq!(field(&send(&api, user, &[json!("card")]).await), "ops[0]");
    let extra = post(
        &api,
        user,
        CHANGES,
        &json!({"ops": [good], "user_id": user}),
    )
    .await;
    assert_eq!(field(&extra), "user_id");
    assert_eq!(
        count_of(&api, "SELECT count(*) FROM cards WHERE user_id = $1", user).await,
        0
    );

    let mut no_edits = edit(Uuid::now_v7(), note(0, "x"), now);
    no_edits.as_object_mut().unwrap().remove("edits");
    let mut no_time = create(Uuid::now_v7(), "venue", now);
    no_time["at"] = json!("noon");
    let mut extra_key = create(Uuid::now_v7(), "venue", now);
    extra_key["user_id"] = json!(user);
    let mut no_word = create(Uuid::now_v7(), "venue", now);
    no_word["card"] = json!({});
    let fine = create(Uuid::now_v7(), "lantern", now);
    let ops = [no_edits, no_time, extra_key, no_word, fine.clone()];
    let answer = push(&api, user, &ops).await;
    assert_eq!(answer["applied"], json!([fine["op_id"]]));
    assert_eq!(
        answer["rejected"],
        json!([
            rejected(&ops[0], "INVALID"),
            rejected(&ops[1], "INVALID"),
            rejected(&ops[2], "INVALID"),
            rejected(&ops[3], "INVALID"),
        ])
    );

    let large = "x".repeat(520 * 1024);
    let reply = post(&api, user, CHANGES, &json!({"ops": [large]})).await;
    assert_eq!(reply.status, 413);
    let body = json!({"ops": [create(Uuid::now_v7(), "atrium", now)]});
    let reply = api.post_as(user, CHANGES, &body, None).await;
    assert_eq!(reply.status, 400, "{}", reply.text());
}

#[tokio::test]
async fn f13_r01_paging_and_bad_cursor() {
    let api = api().await;
    let user = Uuid::now_v7();
    let mut made = Vec::new();
    for headword in ["curator", "itinerary", "venue", "atrium", "lantern"] {
        made.push(word(&api, user, headword).await);
    }
    let names: Vec<String> = made
        .iter()
        .map(|card| card["id"].as_str().unwrap().to_owned())
        .collect();

    let first = changes(&api, user, "?limit=2").await;
    assert_eq!(changed_ids(&first), names[0..2]);
    assert_eq!(first["has_more"], true);
    assert_eq!(first["changes"][0]["kind"], "card_upserted");
    assert_eq!(
        first["changes"][0]["card"],
        read(&api, user, &made[0]).await
    );
    let second = changes(
        &api,
        user,
        &format!("?limit=2&since={}", first["next"].as_str().unwrap()),
    )
    .await;
    assert_eq!(changed_ids(&second), names[2..4]);
    let last = changes(
        &api,
        user,
        &format!("?limit=2&since={}", second["next"].as_str().unwrap()),
    )
    .await;
    assert_eq!(changed_ids(&last), names[4..]);
    assert_eq!(last["has_more"], false);
    let end = last["next"].as_str().unwrap().to_owned();
    let nothing = changes(&api, user, &format!("?since={end}")).await;
    assert_eq!(
        nothing,
        json!({"changes": [], "next": end, "has_more": false})
    );

    // A review, an edit and a delete each show again, once per card.
    let reviewed = review(id_of(&made[1]), "good", instant(&api));
    post(&api, user, REVIEWS, &json!({"items": [reviewed]})).await;
    patch(&api, user, &path(&made[3]), &json!({"ops": note(0, "n")})).await;
    crate::support::cards::delete(&api, user, &format!("{}?revision=1", path(&made[0]))).await;
    let later = changes(&api, user, &format!("?since={end}")).await;
    assert_eq!(
        changed_ids(&later),
        [names[1].clone(), names[3].clone(), names[0].clone()]
    );
    assert_eq!(
        later["changes"][2],
        json!({"kind": "card_deleted", "card_id": names[0]})
    );
    assert_eq!(changed_ids(&changes(&api, user, "").await).len(), 5);

    for bad in [
        "?since=nonsense",
        "?since=c2VxOi0x",
        "?limit=0",
        "?limit=201",
        "?limit=x",
    ] {
        let reply = api.get_as(user, &format!("{CHANGES}{bad}")).await;
        assert_eq!(reply.status, 422, "{bad}: {}", reply.text());
    }
}

#[tokio::test]
async fn f13_r01_changes_never_skip_a_late_commit() {
    let api = api().await;
    let user = Uuid::now_v7();
    let first = card(&api.db.pool, user, "curator").await;
    let second = card(&api.db.pool, user, "itinerary").await;
    let start = changes(&api, user, "").await["next"]
        .as_str()
        .unwrap()
        .to_owned();
    let touch = "UPDATE cards SET updated_at = now() WHERE user_id = $1 AND id = $2";

    let mut early = api.db.pool.begin().await.unwrap();
    sqlx::query(touch)
        .bind(user)
        .bind(first)
        .execute(&mut *early)
        .await
        .unwrap();
    let mut late = api.db.pool.begin().await.unwrap();
    sqlx::query(touch)
        .bind(user)
        .bind(second)
        .execute(&mut *late)
        .await
        .unwrap();
    late.commit().await.unwrap();

    let seen = changes(&api, user, &format!("?since={start}")).await;
    assert_eq!(changed_ids(&seen), [second.to_string()]);
    early.commit().await.unwrap();
    let after = changes(
        &api,
        user,
        &format!("?since={}", seen["next"].as_str().unwrap()),
    )
    .await;
    assert_eq!(changed_ids(&after), [first.to_string()]);
}

/// Cards that were there before the change log came.
#[tokio::test]
async fn f13_r01_existing_cards_are_in_the_feed_after_the_migration() {
    use crate::support::Db;
    use common::db::{
        ProvisionRequest, Service, ServiceCredential, connect_with, provision,
        run_service_migrations,
    };
    use test_support::postgres::TestDatabase;

    const CHANGE: i64 = 20270106000001;
    let db = TestDatabase::create().await.unwrap();
    let mut admin = db.admin_connection().await.unwrap();
    provision(
        &mut admin,
        &ProvisionRequest {
            database: db.name(),
            role_prefix: db.role_prefix(),
            credentials: &[ServiceCredential::development(Service::Learning)],
        },
    )
    .await
    .unwrap();
    drop(admin);
    let options = db.options_for(
        Service::Learning.account(),
        &ServiceCredential::development(Service::Learning).password,
    );
    let pool = connect_with(options, Service::Learning).await.unwrap();
    let mut older = learning::migrator();
    older.migrations = older
        .migrations
        .iter()
        .filter(|migration| migration.version < CHANGE)
        .cloned()
        .collect::<Vec<_>>()
        .into();
    run_service_migrations(&pool, &older).await.unwrap();
    let db = Db { db, pool };
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    for (owner, name) in [(user, "a"), (user, "b"), (other, "c")] {
        sqlx::query(
            "INSERT INTO cards (id, user_id, headword, headword_key, meaning_key, created_at, \
             updated_at) VALUES ($1, $2, $3, $3, $3, now(), now())",
        )
        .bind(Uuid::now_v7())
        .bind(owner)
        .bind(name)
        .execute(&db.pool)
        .await
        .unwrap();
    }

    run_service_migrations(&db.pool, &learning::migrator())
        .await
        .unwrap();
    let logged: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT h.user_id, h.seq, count(c.card_id) FROM sync_heads h \
         JOIN card_changes c ON c.user_id = h.user_id AND c.seq <= h.seq \
         GROUP BY h.user_id, h.seq ORDER BY h.seq",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(logged, [(other, 1, 1), (user, 2, 2)]);
}

/// A published topic the learner stands on since last week, with a review due.
struct Standing {
    api: Api,
    user: Uuid,
    content: crate::support::grammar_files::Content,
    /// `(exercise_id, right answer)` of the rule-graded exercises.
    exercises: Vec<(Uuid, Value)>,
}

impl Standing {
    async fn new() -> Self {
        let api = api().await;
        api.clock.set(at(MORNING));
        let content = sessions::course(&api, &sessions::EIGHT_AND_FOUR).await;
        let user = Uuid::now_v7();
        stand(&api, user, instant(&api) - Duration::days(7)).await;
        let rows: Vec<(Uuid, String, sqlx::types::Json<Value>)> = sqlx::query_as(
            "SELECT exercise_id, kind, content FROM grammar_exercises \
             WHERE topic_code = $1 AND kind <> 'own_sentence' ORDER BY source_ref",
        )
        .bind(TOPIC)
        .fetch_all(&api.db.pool)
        .await
        .unwrap();
        let exercises = rows
            .into_iter()
            .map(|(id, _, content)| (id, content.0["accepted"][0].clone()))
            .collect();
        Self {
            api,
            user,
            content,
            exercises,
        }
    }

    fn right(&self, index: usize, when: OffsetDateTime) -> Value {
        let (id, value) = &self.exercises[index];
        answer(*id, value.clone(), when)
    }

    fn wrong(&self, index: usize, when: OffsetDateTime) -> Value {
        answer(self.exercises[index].0, json!("certainly not this"), when)
    }

    /// `(level, stage, next_review_at)`.
    async fn standing(&self) -> (String, i16, Option<OffsetDateTime>) {
        sqlx::query_as(
            "SELECT level, review_stage, next_review_at FROM grammar_mastery \
             WHERE user_id = $1 AND topic_code = $2",
        )
        .bind(self.user)
        .bind(TOPIC)
        .fetch_one(&self.api.db.pool)
        .await
        .unwrap()
    }

    async fn results(&self) -> i64 {
        count_of(
            &self.api,
            "SELECT count(*) FROM grammar_review_results WHERE user_id = $1",
            self.user,
        )
        .await
    }

    /// `(mode, state, offline_day, summary)` of the sessions, oldest day first.
    async fn sessions(&self) -> Vec<(String, String, Option<time::Date>, Value)> {
        let rows: Vec<(String, String, Option<time::Date>, Option<Value>)> = sqlx::query_as(
            "SELECT mode, state, offline_day, summary FROM grammar_sessions \
                 WHERE user_id = $1 ORDER BY offline_day",
        )
        .bind(self.user)
        .fetch_all(&self.api.db.pool)
        .await
        .unwrap();
        rows.into_iter()
            .map(|(mode, state, day, summary)| (mode, state, day, summary.unwrap_or_default()))
            .collect()
    }
}

async fn stand(api: &Api, user: Uuid, when: OffsetDateTime) {
    let mut conn = api.db.pool.acquire().await.unwrap();
    let put = PutMastery {
        topic_code: TOPIC,
        level: learning::grammar::Mastery::Learning,
        review_stage: 0,
        next_review_at: Some(when + Duration::days(1)),
    };
    grammar::put_mastery(&mut conn, user, &put, when)
        .await
        .unwrap();
}

#[tokio::test]
async fn f13_r03_offline_grammar_review_moves_the_date_once() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let now = instant(api);
    let when = now - Duration::hours(2);
    let day = learning::vocab::schedule::local_date(when);
    let before = topic.standing().await;

    // Five answers are not a review yet.
    let first: Vec<Value> = (0..5).map(|index| topic.right(index, when)).collect();
    let reply = push(api, user, &first).await;
    assert_eq!(reply["applied"], json!(ids(&first)), "{reply}");
    assert_eq!(topic.standing().await, before);
    assert_eq!(topic.results().await, 0);

    let second = [
        topic.right(5, when + Duration::minutes(1)),
        topic.wrong(6, when + Duration::minutes(2)),
    ];
    push(api, user, &second).await;
    // A study day starts at midnight in Vietnam.
    let moved = (day + Duration::days(3)).midnight().assume_utc() - Duration::hours(7);
    assert_eq!(
        topic.standing().await,
        ("learning".to_owned(), 1, Some(moved))
    );
    assert_eq!(topic.results().await, 1);
    let sessions = topic.sessions().await;
    assert_eq!(sessions.len(), 1);
    let (mode, state, offline_day, summary) = &sessions[0];
    assert_eq!((mode.as_str(), state.as_str()), ("review", "finished"));
    assert_eq!(*offline_day, Some(day));
    assert_eq!(summary["answered"], 7);
    assert_eq!(summary["correct"], 6);
    assert_eq!(summary["mastery_before"], "learning");

    // More answers count, and the date does not move again.
    let more = [
        topic.wrong(7, when + Duration::minutes(3)),
        topic.wrong(8, when + Duration::minutes(4)),
        topic.right(0, when + Duration::minutes(5)),
    ];
    push(api, user, &more).await;
    assert_eq!(topic.standing().await.2, Some(moved));
    assert_eq!(topic.results().await, 1);
    let sessions = topic.sessions().await;
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].3["answered"], 9,
        "a second answer is not counted"
    );
    assert_eq!(sessions[0].3["correct"], 6);

    // A wrong answer is a mistake of the time it was given.
    let mistake: (bool, Option<String>, OffsetDateTime) = sqlx::query_as(
        "SELECT counted, error_code, created_at FROM grammar_answers WHERE op_id = $1::uuid",
    )
    .bind(second[1]["op_id"].as_str().unwrap())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        mistake,
        (true, Some("SVA-01".to_owned()), when + Duration::minutes(2))
    );
}

#[tokio::test]
async fn f13_r03_a_review_is_judged_on_all_the_answers_of_the_call() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let when = instant(api) - Duration::hours(2);
    let ops: Vec<Value> = (0..6)
        .map(|index| topic.right(index, when))
        .chain((6..8).map(|index| topic.wrong(index, when)))
        .collect();
    push(api, user, &ops).await;

    // 6 of 8 keeps the stage; the first six alone would have moved it up.
    let (_, stage, _) = topic.standing().await;
    assert_eq!(stage, 0);
    let result: (i16, i16) =
        sqlx::query_as("SELECT answered, correct FROM grammar_review_results WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(result, (8, 6));
    assert_eq!(topic.sessions().await[0].3["mastery_before"], "learning");
}

#[tokio::test]
async fn f13_r03_an_answer_the_database_cannot_hold_is_refused_alone() {
    let topic = Standing::new().await;
    let when = instant(&topic.api) - Duration::hours(1);
    let reorder: Uuid = sqlx::query_scalar(
        "SELECT exercise_id FROM grammar_exercises \
         WHERE topic_code = $1 AND kind = 'reorder' LIMIT 1",
    )
    .bind(TOPIC)
    .fetch_one(&topic.api.db.pool)
    .await
    .unwrap();
    let ops = [
        answer(topic.exercises[0].0, json!("a\0"), when),
        answer(reorder, json!(["the", "cu\0rator"]), when),
        topic.right(1, when),
    ];
    let reply = push(&topic.api, topic.user, &ops).await;
    assert_eq!(reply["applied"], json!([ops[2]["op_id"]]), "{reply}");
    assert_eq!(
        reply["rejected"],
        json!([rejected(&ops[0], "INVALID"), rejected(&ops[1], "INVALID")])
    );
}

#[tokio::test]
async fn f13_r03_a_newer_online_review_is_not_overwritten() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let now = instant(api);
    stand(api, user, now - Duration::minutes(1)).await;
    let before = topic.standing().await;

    let older = now - Duration::hours(3);
    let ops: Vec<Value> = (0..7).map(|index| topic.right(index, older)).collect();
    let reply = push(api, user, &ops).await;
    assert_eq!(reply["applied"], json!(ids(&ops)));
    assert_eq!(topic.standing().await, before);
    assert_eq!(topic.results().await, 0);

    // Decided once: a later answer does not run the rules after all.
    push(api, user, &[topic.right(7, now)]).await;
    assert_eq!(topic.standing().await, before);
    assert_eq!(topic.results().await, 0);
}

#[tokio::test]
async fn f13_r03_each_day_is_its_own_review_and_old_lessons_still_answer() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let now = instant(api);
    let monday = now - Duration::days(5);
    let ops: Vec<Value> = (0..6)
        .map(|index| topic.right(index, monday))
        .chain((0..6).map(|index| topic.right(index, now - Duration::hours(1))))
        .collect();
    // The lesson got a new version after the exercises were downloaded.
    sessions::next_version(api, &topic.content, TOPIC, |_| {}).await;

    let reply = push(api, user, &ops).await;
    assert_eq!(reply["rejected"], json!([]), "{reply}");
    assert_eq!(topic.sessions().await.len(), 2);
    assert_eq!(topic.results().await, 2);
    let (level, stage, _) = topic.standing().await;
    assert_eq!(level, "good_at_exercises", "two good rounds on two days");
    assert_eq!(stage, 2);
}

#[tokio::test]
async fn f13_r03_without_a_standing_nothing_moves() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let now = instant(api);

    // A learner who never had the lesson: the answers are kept, no standing appears.
    let newcomer = Uuid::now_v7();
    let ops: Vec<Value> = (0..7).map(|index| topic.right(index, now)).collect();
    let reply = push(api, newcomer, &ops).await;
    assert_eq!(reply["applied"], json!(ids(&ops)));
    assert_eq!(
        count_of(
            api,
            "SELECT count(*) FROM grammar_mastery WHERE user_id = $1",
            newcomer
        )
        .await,
        0
    );
    assert_eq!(
        count_of(
            api,
            "SELECT count(*) FROM grammar_answers WHERE user_id = $1",
            newcomer
        )
        .await,
        7
    );

    // An exercise the learner reported is answered but not counted.
    let reported = topic.exercises[0].0;
    sqlx::query(
        "INSERT INTO grammar_exercise_reports (report_id, user_id, exercise_id, reason, state, \
         created_at, updated_at) VALUES ($1, $2, $3, 'other', 'open', now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .bind(reported)
    .execute(&api.db.pool)
    .await
    .unwrap();
    push(api, user, &[topic.right(0, now)]).await;
    assert_eq!(topic.sessions().await[0].3["answered"], 0);

    // Only rule-graded exercises the learner could be asked.
    sqlx::query("UPDATE grammar_exercises SET state = 'held' WHERE exercise_id = $1")
        .bind(topic.exercises[2].0)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let start = sessions::start_topic(api, user, TOPIC, "lesson").await;
    assert_eq!(start.status, 201, "{}", start.text());
    let own: Uuid = sqlx::query_scalar(
        "SELECT exercise_id FROM grammar_exercises WHERE kind = 'own_sentence' LIMIT 1",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    let bad = [
        answer(own, json!("I work here."), now),
        answer(topic.exercises[1].0, json!(["not", "a", "text"]), now),
        answer(topic.exercises[2].0, json!("x"), now),
        answer(Uuid::now_v7(), json!("x"), now),
    ];
    let reply = push(api, user, &bad).await;
    assert_eq!(
        reply["rejected"],
        json!([
            rejected(&bad[0], "INVALID"),
            rejected(&bad[1], "INVALID"),
            rejected(&bad[2], "NOT_FOUND"),
            rejected(&bad[3], "NOT_FOUND"),
        ])
    );
}

#[tokio::test]
async fn f13_r01_an_op_already_answered_online_is_a_duplicate() {
    let topic = Standing::new().await;
    let (api, user) = (&topic.api, topic.user);
    let start = sessions::start_topic(api, user, TOPIC, "review").await;
    assert_eq!(start.status, 201, "{}", start.text());
    let session = start.json();
    let asked: Uuid = session["exercises"][0]["exercise_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (exercise, value) = topic
        .exercises
        .iter()
        .find(|(exercise, _)| *exercise == asked)
        .cloned()
        .unwrap();
    let session_id = session["session_id"].as_str().unwrap();
    let mut offline = answer(exercise, value.clone(), instant(api));
    let online = api
        .post_as(
            user,
            &format!("{}/{session_id}/answers", sessions::SESSIONS),
            &json!({"op_id": offline["op_id"], "exercise_id": exercise, "value": value}),
            Some(&key()),
        )
        .await;
    assert_eq!(online.status, 200, "{}", online.text());
    offline["value"] = json!("another try");
    let reply = push(api, user, std::slice::from_ref(&offline)).await;
    assert_eq!(reply["duplicates"], json!([offline["op_id"]]));
    assert_eq!(reply["applied"], json!([]));
    assert_eq!(topic.sessions().await.len(), 1);
}

#[tokio::test]
async fn f13_r01_an_exam_closes_the_push_and_the_feed() {
    let api = api().await;
    let user = Uuid::now_v7();
    api.practice.answer(Ok(learning::practice::ActiveExam {
        attempt_id: Some(Uuid::now_v7()),
        section_ids: vec![Uuid::now_v7()],
    }));
    let now = instant(&api);
    let op = create(Uuid::now_v7(), "curator", now);
    let reply = send(&api, user, &[op]).await;
    assert_eq!(
        (reply.status, reply.code()),
        (409, "EXAM_IN_PROGRESS".to_owned())
    );
    let reply = api.get_as(user, CHANGES).await;
    assert_eq!(
        (reply.status, reply.code()),
        (409, "EXAM_IN_PROGRESS".to_owned())
    );
    // Reviews are never locked, so nothing done offline is lost.
    let id = card(&api.db.pool, user, "venue").await;
    let item = review(id, "good", now);
    let reply = post(&api, user, REVIEWS, &json!({"items": [item]})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
}

/// The schedule that a record call of the store computes is the one of the feed.
#[tokio::test]
async fn f13_r01_a_review_recorded_by_the_server_is_in_the_feed() {
    let api = api().await;
    let user = Uuid::now_v7();
    let id = card(&api.db.pool, user, "curator").await;
    let end = changes(&api, user, "").await["next"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut tx = api.db.pool.begin().await.unwrap();
    let item = Item::Review(NewReview {
        op_id: Uuid::now_v7(),
        card_id: id,
        memory: Memory::Read,
        game: Game::Flashcard,
        rating: Rating::Good,
        elapsed_ms: 10,
        reviewed_at: instant(&api),
    });
    reviews::record(&mut tx, user, &[item], instant(&api))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let later = changes(&api, user, &format!("?since={end}")).await;
    assert_eq!(changed_ids(&later), [id.to_string()]);
}
