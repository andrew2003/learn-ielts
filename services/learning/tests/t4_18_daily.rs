//! The daily session: the first build, the ETag, the ops, progress, rebuild and the numbers
//! around it (F10-R02, F10-R07).

#![cfg(test)]

use std::collections::BTreeSet;

use common::events::{Outcome, handle_delivery};
use learning::events::profile::{PROFILE_SUBJECT, ProfileHandler};
use learning::identity::fake::FakeIdentity;
use learning::store::reviews::{self, Item, NewReview};
use learning::vocab::{Game, Memory, Rating};
use serde_json::{Value, json};
use time::macros::{date, datetime};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::cards::errors;
use crate::support::daily::{NOW, VN, learn, new_key, seed_wrongs, standard};
use crate::support::grammar_sessions::at;
use crate::support::vocab::{insert, new_card};
use crate::support::{Api, Reply, context, delivery};

const DAILY: &str = "/api/v1/daily-session";
const REBUILD: &str = "/api/v1/daily-session/rebuild";
const THREE: [&str; 3] = [
    "2027-03-06T03:00:00Z",
    "2027-03-08T03:00:00Z",
    "2027-03-10T01:00:00Z",
];

fn progress_path(item: &str) -> String {
    format!("{DAILY}/items/{item}/progress")
}

/// A learner with a 45 minute day and a repeated article error: listening and one lesson.
async fn ready() -> (Api, Uuid) {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &THREE).await;
    (api, user)
}

/// A word that was learned long ago, so it is due now.
async fn due_card(api: &Api, user: Uuid, headword: &str) {
    let card = new_card(user, headword);
    let id = card.id;
    insert(&api.db.pool, &card).await;
    let at = api.now() - Duration::days(40);
    let items: Vec<Item> = [Memory::Read, Memory::Listen]
        .iter()
        .map(|memory| {
            Item::Review(NewReview {
                op_id: Uuid::now_v7(),
                card_id: id,
                memory: *memory,
                game: Game::Flashcard,
                rating: Rating::Good,
                elapsed_ms: 1000,
                reviewed_at: at,
            })
        })
        .collect();
    let mut tx = api.db.pool.begin().await.unwrap();
    reviews::record(&mut tx, user, &items, api.now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn get(api: &Api, user: Uuid) -> Reply {
    let reply = api.get_as(user, DAILY).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply
}

fn etag(reply: &Reply) -> String {
    reply.header("etag").unwrap_or_default()
}

async fn patch(api: &Api, user: Uuid, etag: Option<&str>, ops: Value) -> Reply {
    let key = new_key();
    let mut headers = vec![("Idempotency-Key", key.as_str())];
    if let Some(etag) = etag {
        headers.push(("If-Match", etag));
    }
    api.call_as("PATCH", user, DAILY, Some(&json!({"ops": ops})), &headers)
        .await
}

async fn progress(api: &Api, user: Uuid, item: &str, body: Value) -> Reply {
    api.post_as(user, &progress_path(item), &body, Some(&new_key()))
        .await
}

async fn rebuild(api: &Api, user: Uuid, body: Value) -> Reply {
    api.post_as(user, REBUILD, &body, Some(&new_key())).await
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().unwrap()
}

fn ids(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| item["item_id"].as_str().unwrap().to_owned())
        .collect()
}

fn kinds_of(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| item["kind"].as_str().unwrap().to_owned())
        .collect()
}

fn item_of_kind<'a>(body: &'a Value, kind: &str) -> &'a Value {
    items(body)
        .iter()
        .find(|item| item["kind"] == kind)
        .unwrap_or_else(|| panic!("no {kind} in {body}"))
}

fn id_of<'a>(body: &'a Value, kind: &str) -> &'a str {
    item_of_kind(body, kind)["item_id"].as_str().unwrap()
}

fn minutes_of(body: &Value) -> i64 {
    items(body)
        .iter()
        .map(|item| item["minutes"].as_i64().unwrap())
        .sum()
}

/// No two items hold the same thing, and no error code has two items.
fn every_item_once(body: &Value) {
    let mut things = BTreeSet::new();
    for item in items(body) {
        let thing = format!(
            "{}|{}|{}|{}",
            item["kind"],
            item["target"]["topic_code"],
            item["target"]["pattern_id"],
            item["target"]["section_id"]
        );
        assert!(things.insert(thing.clone()), "{thing} twice in {body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f10_r02_first_get_builds_one_session_and_parallel_first_gets_agree() {
    let (api, user) = ready().await;
    let calls: Vec<_> = (0..8).map(|_| api.get_as(user, DAILY)).collect();
    let replies = futures_util::future::join_all(calls).await;
    for reply in &replies {
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    let first = replies[0].json();
    for reply in &replies {
        assert_eq!(ids(&reply.json()), ids(&first));
        assert_eq!(etag(reply), etag(&replies[0]));
    }
    assert_eq!(first["date"], "2027-03-10");
    assert_eq!(first["state"], "planned");
    assert_eq!(first["light"], false);
    assert_eq!(kinds_of(&first), ["listening_guided", "grammar_lesson"]);
    assert_eq!(first["minutes_planned"], 35);
    assert_eq!(minutes_of(&first), 35);
    assert_eq!(etag(&replies[0]), "\"1\"");
    let lesson = item_of_kind(&first, "grammar_lesson");
    assert_eq!(lesson["reason"]["code"], "REPEATED_ERROR");
    assert_eq!(lesson["target"]["topic_code"], "GR-2-04");
    assert_eq!(lesson["state"], "pending");
    assert_eq!(lesson["position"], Value::Null);
    assert_eq!(api.db.count("SELECT count(*) FROM daily_sessions").await, 1);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM daily_session_items")
            .await,
        2
    );
}

#[tokio::test]
async fn f10_r02_etag_changes_with_every_change_and_a_stale_if_match_is_412() {
    let (api, user) = ready().await;
    let first = get(&api, user).await;
    let body = first.json();
    assert_eq!(etag(&first), "\"1\"");

    let without = patch(
        &api,
        user,
        None,
        json!([{"op": "remove", "item_id": id_of(&body, "grammar_lesson")}]),
    )
    .await;
    assert_eq!(without.status, 400, "{}", without.text());

    let moved = patch(
        &api,
        user,
        Some("\"1\""),
        json!([{"op": "move", "item_id": id_of(&body, "grammar_lesson"), "to_index": 0}]),
    )
    .await;
    assert_eq!(moved.status, 200, "{}", moved.text());
    assert_eq!(etag(&moved), "\"2\"");
    assert_eq!(
        kinds_of(&moved.json()),
        ["grammar_lesson", "listening_guided"]
    );

    let stale = patch(
        &api,
        user,
        Some("\"1\""),
        json!([{"op": "remove", "item_id": id_of(&body, "grammar_lesson")}]),
    )
    .await;
    assert_eq!(stale.status, 412, "{}", stale.text());
    assert_eq!(stale.code(), "PRECONDITION_FAILED");
    let not_a_version = patch(
        &api,
        user,
        Some("\"abc\""),
        json!([{"op": "remove", "item_id": id_of(&body, "grammar_lesson")}]),
    )
    .await;
    assert_eq!(not_a_version.status, 412);

    let now = get(&api, user).await;
    assert_eq!(etag(&now), "\"2\"");
    assert_eq!(
        kinds_of(&now.json()),
        ["grammar_lesson", "listening_guided"]
    );

    let started = progress(
        &api,
        user,
        id_of(&body, "listening_guided"),
        json!({"state": "in_progress", "position": {"step": "play", "index": 2}}),
    )
    .await;
    assert_eq!(started.status, 200, "{}", started.text());
    assert_eq!(etag(&started), "\"3\"");

    let weak = patch(
        &api,
        user,
        Some("W/\"3\""),
        json!([{"op": "move", "item_id": id_of(&body, "grammar_lesson"), "to_index": 1}]),
    )
    .await;
    assert_eq!(weak.status, 200, "{}", weak.text());
    assert_eq!(etag(&weak), "\"4\"");
}

#[tokio::test]
async fn f10_r02_ops_are_all_or_none() {
    let (api, user) = ready().await;
    let first = get(&api, user).await;
    let body = first.json();
    let missing = Uuid::now_v7();
    let reply = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([
            {"op": "remove", "item_id": id_of(&body, "grammar_lesson")},
            {"op": "move", "item_id": missing, "to_index": 0},
        ]),
    )
    .await;
    assert_eq!(reply.status, 404, "{}", reply.text());
    let after = get(&api, user).await;
    assert_eq!(etag(&after), etag(&first));
    assert_eq!(ids(&after.json()), ids(&body));

    let shape = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "remove", "item_id": id_of(&body, "grammar_lesson")}, {"op": "fly"}]),
    )
    .await;
    assert_eq!(
        errors(&shape),
        [("ops[1].op".to_owned(), "INVALID".to_owned())]
    );
    assert_eq!(etag(&get(&api, user).await), etag(&first));
}

#[tokio::test]
async fn f10_r02_remove_defer_replace_add_move_work_and_keep_every_item_once() {
    let (api, user) = ready().await;
    due_card(&api, user, "alpha").await;
    let first = get(&api, user).await;
    let body = first.json();
    every_item_once(&body);
    assert!(
        kinds_of(&body).contains(&"vocab_review".to_owned()),
        "{body}"
    );
    let before_minutes = minutes_of(&body);

    // A kind that is already in the session, and a kind with no candidate, add nothing.
    let twice = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "add", "kind": "vocab_review"}]),
    )
    .await;
    assert_eq!(
        errors(&twice),
        [("ops[0]".to_owned(), "NOTHING_TO_ADD".to_owned())]
    );
    let none = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "add", "kind": "grammar_review"}]),
    )
    .await;
    assert_eq!(
        errors(&none),
        [("ops[0]".to_owned(), "NOTHING_TO_ADD".to_owned())]
    );

    // Remove, then add the same kind back: it is a new item, made by the learner.
    let removed = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([
            {"op": "remove", "item_id": id_of(&body, "vocab_review")},
            {"op": "add", "kind": "vocab_review", "minutes": 7},
        ]),
    )
    .await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    let after = removed.json();
    every_item_once(&after);
    let review = item_of_kind(&after, "vocab_review");
    assert_ne!(
        review["item_id"],
        item_of_kind(&body, "vocab_review")["item_id"]
    );
    assert_eq!(review["reason"]["code"], "ADDED_BY_YOU");
    assert_eq!(review["minutes"], 7);
    assert_eq!(items(&after).len(), items(&body).len());
    assert_eq!(
        after["minutes_planned"].as_i64().unwrap(),
        before_minutes
            - item_of_kind(&body, "vocab_review")["minutes"]
                .as_i64()
                .unwrap()
            + 7
    );

    // Replace a pending item by another kind; it takes the minutes of that kind.
    let replaced = patch(&api, user, Some(&etag(&removed)), json!([
        {"op": "replace", "item_id": id_of(&after, "listening_guided"), "kind": "grammar_lesson"},
    ])).await;
    assert_eq!(replaced.status, 200, "{}", replaced.text());
    let replaced_body = replaced.json();
    every_item_once(&replaced_body);
    assert!(!kinds_of(&replaced_body).contains(&"listening_guided".to_owned()));
    let lesson = items(&replaced_body)
        .iter()
        .find(|item| item["item_id"] == item_of_kind(&after, "listening_guided")["item_id"])
        .unwrap();
    assert_eq!(lesson["kind"], "grammar_lesson");
    assert_eq!(lesson["reason"]["code"], "ADDED_BY_YOU");
    assert_eq!(lesson["minutes"], 10);
    assert_ne!(lesson["target"]["topic_code"], "GR-2-04");

    // Replace needs a candidate.
    let nothing = patch(
        &api,
        user,
        Some(&etag(&replaced)),
        json!([
            {"op": "replace", "item_id": lesson["item_id"], "kind": "grammar_review"},
        ]),
    )
    .await;
    assert_eq!(
        errors(&nothing),
        [("ops[0]".to_owned(), "NOTHING_TO_ADD".to_owned())]
    );

    // Move to the front and to a place past the end.
    let last = ids(&replaced_body).pop().unwrap();
    let to_front = patch(
        &api,
        user,
        Some(&etag(&replaced)),
        json!([{"op": "move", "item_id": last, "to_index": 0}]),
    )
    .await;
    assert_eq!(to_front.status, 200, "{}", to_front.text());
    assert_eq!(ids(&to_front.json())[0], last);
    let first_id = ids(&to_front.json())[0].clone();
    let to_end = patch(
        &api,
        user,
        Some(&etag(&to_front)),
        json!([{"op": "move", "item_id": first_id, "to_index": 99}]),
    )
    .await;
    assert_eq!(to_end.status, 200, "{}", to_end.text());
    assert_eq!(ids(&to_end.json()).last().unwrap(), &first_id);
    every_item_once(&to_end.json());

    // Unknown fields and kinds are refused.
    let unknown = patch(
        &api,
        user,
        Some(&etag(&to_end)),
        json!([{"op": "add", "kind": "essay"}]),
    )
    .await;
    assert_eq!(
        errors(&unknown),
        [("ops[0].kind".to_owned(), "INVALID".to_owned())]
    );
}

#[tokio::test]
async fn f10_r02_the_twenty_first_item_is_refused() {
    let (api, user) = ready().await;
    due_card(&api, user, "alpha").await;
    let first = get(&api, user).await;
    let body = first.json();
    let removed = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "remove", "item_id": id_of(&body, "vocab_review")}]),
    )
    .await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    let live = items(&removed.json()).len();
    let session: Uuid =
        sqlx::query_scalar("SELECT session_id FROM daily_sessions WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    for number in 0..(20 - live) {
        sqlx::query(
            "INSERT INTO daily_session_items (item_id, session_id, user_id, ord, kind, section_id, \
             minutes, reason, state, origin, updated_at) \
             VALUES ($1, $2, $3, $4, 'listening_exercise', $5, 5, '{\"code\":\"ADDED_BY_YOU\",\"params\":{}}', \
             'pending', 'user', $6)",
        )
        .bind(Uuid::now_v7())
        .bind(session)
        .bind(user)
        .bind(i32::try_from(10 + number).unwrap())
        .bind(Uuid::now_v7())
        .bind(api.now())
        .execute(&api.db.pool)
        .await
        .unwrap();
    }
    let full = get(&api, user).await;
    assert_eq!(items(&full.json()).len(), 20);
    let reply = patch(
        &api,
        user,
        Some(&etag(&full)),
        json!([{"op": "add", "kind": "vocab_review"}]),
    )
    .await;
    assert_eq!(
        errors(&reply),
        [("ops[0]".to_owned(), "TOO_MANY_ITEMS".to_owned())]
    );
    let still = get(&api, user).await;
    assert_eq!(etag(&still), etag(&full));
}

#[tokio::test]
async fn f10_r02_deferred_item_comes_first_tomorrow_and_not_again_today_after_rebuild() {
    let (api, user) = ready().await;
    let first = get(&api, user).await;
    let body = first.json();
    let lesson = id_of(&body, "grammar_lesson").to_owned();
    assert_eq!(kinds_of(&body)[0], "listening_guided");

    let deferred = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "defer", "item_id": lesson}]),
    )
    .await;
    assert_eq!(deferred.status, 200, "{}", deferred.text());
    assert_eq!(kinds_of(&deferred.json()), ["listening_guided"]);

    let again = rebuild(&api, user, json!({})).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert!(!ids(&again.json()).contains(&lesson));
    assert!(
        items(&again.json())
            .iter()
            .all(|item| item["target"]["topic_code"] != "GR-2-04"),
        "{}",
        again.text()
    );

    api.clock.set(at("2027-03-11T03:00:00Z"));
    let tomorrow = get(&api, user).await.json();
    assert_eq!(tomorrow["date"], "2027-03-11");
    let kinds = kinds_of(&tomorrow);
    assert_eq!(kinds[0], "grammar_lesson", "{tomorrow}");
    assert_eq!(items(&tomorrow)[0]["target"]["topic_code"], "GR-2-04");
    every_item_once(&tomorrow);
}

#[tokio::test]
async fn f10_r02_a_done_item_cannot_be_deferred() {
    let (api, user) = ready().await;
    let first = get(&api, user).await;
    let body = first.json();
    let lesson = id_of(&body, "grammar_lesson").to_owned();
    let done = progress(&api, user, &lesson, json!({"state": "done"})).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let current = get(&api, user).await;
    let reply = patch(
        &api,
        user,
        Some(&etag(&current)),
        json!([{"op": "defer", "item_id": lesson}]),
    )
    .await;
    assert_eq!(
        errors(&reply),
        [("ops[0].item_id".to_owned(), "ALREADY_DONE".to_owned())]
    );
}

#[tokio::test]
async fn f10_r07_pause_keeps_the_position_and_a_second_item_pauses_the_first() {
    let (api, user) = ready().await;
    let body = get(&api, user).await.json();
    let listening = id_of(&body, "listening_guided").to_owned();
    let lesson = id_of(&body, "grammar_lesson").to_owned();

    let started = progress(
        &api,
        user,
        &listening,
        json!({"state": "in_progress", "position": {"step": "play", "index": 3}}),
    )
    .await;
    assert_eq!(started.status, 200, "{}", started.text());
    let started_body = started.json();
    assert_eq!(
        item_of_kind(&started_body, "listening_guided")["state"],
        "in_progress"
    );
    assert_eq!(
        item_of_kind(&started_body, "listening_guided")["position"],
        json!({"step": "play", "index": 3, "ref_id": null})
    );
    assert_eq!(started_body["state"], "in_progress");

    let second = progress(&api, user, &lesson, json!({"state": "in_progress"})).await;
    assert_eq!(second.status, 200, "{}", second.text());
    let second_body = second.json();
    let first_item = item_of_kind(&second_body, "listening_guided");
    assert_eq!(first_item["state"], "paused");
    assert_eq!(first_item["position"]["index"], 3);
    assert_eq!(
        item_of_kind(&second_body, "grammar_lesson")["state"],
        "in_progress"
    );

    let paused = progress(&api, user, &lesson, json!({"state": "paused"})).await;
    assert_eq!(paused.status, 200, "{}", paused.text());
    let reread = get(&api, user).await.json();
    assert_eq!(
        item_of_kind(&reread, "listening_guided")["position"]["step"],
        "play"
    );
    assert_eq!(item_of_kind(&reread, "grammar_lesson")["state"], "paused");

    let done = progress(&api, user, &listening, json!({"state": "done"})).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let done_body = done.json();
    assert_eq!(
        item_of_kind(&done_body, "listening_guided")["position"],
        Value::Null
    );
    assert_eq!(done_body["state"], "in_progress");

    let all = progress(&api, user, &lesson, json!({"state": "done"})).await;
    assert_eq!(all.json()["state"], "done");

    let bad = progress(&api, user, &lesson, json!({"state": "pending"})).await;
    assert_eq!(errors(&bad), [("state".to_owned(), "INVALID".to_owned())]);
    let long = progress(
        &api,
        user,
        &lesson,
        json!({"state": "paused", "position": {"step": "x".repeat(65)}}),
    )
    .await;
    assert_eq!(
        errors(&long),
        [("position.step".to_owned(), "INVALID".to_owned())]
    );
    let missing_key = api
        .post_as(
            user,
            &progress_path(&lesson),
            &json!({"state": "done"}),
            None,
        )
        .await;
    assert_eq!(missing_key.status, 400);
}

#[tokio::test]
async fn f10_r07_done_cannot_be_undone_and_the_same_key_replays() {
    let (api, user) = ready().await;
    let body = get(&api, user).await.json();
    let lesson = id_of(&body, "grammar_lesson").to_owned();
    let key = new_key();
    let request = json!({"state": "done"});
    let first = api
        .post_as(user, &progress_path(&lesson), &request, Some(&key))
        .await;
    assert_eq!(first.status, 200, "{}", first.text());

    let undo = progress(&api, user, &lesson, json!({"state": "paused"})).await;
    assert_eq!(
        errors(&undo),
        [("state".to_owned(), "ALREADY_DONE".to_owned())]
    );
    let restart = progress(&api, user, &lesson, json!({"state": "in_progress"})).await;
    assert_eq!(
        errors(&restart),
        [("state".to_owned(), "ALREADY_DONE".to_owned())]
    );

    let moved = progress(
        &api,
        user,
        id_of(&body, "listening_guided"),
        json!({"state": "done"}),
    )
    .await;
    assert_eq!(moved.status, 200, "{}", moved.text());

    let replay = api
        .post_as(user, &progress_path(&lesson), &request, Some(&key))
        .await;
    assert_eq!(replay.status, 200, "{}", replay.text());
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(replay.bytes, first.bytes);
    assert_eq!(etag(&replay), etag(&get(&api, user).await));
    assert_ne!(etag(&replay), etag(&first));

    let other = api
        .post_as(
            user,
            &progress_path(&lesson),
            &json!({"state": "paused"}),
            Some(&key),
        )
        .await;
    assert_eq!(other.status, 422);
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
}

#[tokio::test]
async fn f10_r07_another_learners_item_is_404() {
    let (api, user) = ready().await;
    let body = get(&api, user).await.json();
    let lesson = id_of(&body, "grammar_lesson").to_owned();
    let stranger = Uuid::now_v7();
    let theirs = get(&api, stranger).await;
    assert!(
        ids(&theirs.json())
            .iter()
            .all(|id| !ids(&body).contains(id))
    );

    let reply = progress(&api, stranger, &lesson, json!({"state": "done"})).await;
    assert_eq!(reply.status, 404, "{}", reply.text());
    let patched = patch(
        &api,
        stranger,
        Some(&etag(&theirs)),
        json!([{"op": "remove", "item_id": lesson}]),
    )
    .await;
    assert_eq!(patched.status, 404, "{}", patched.text());
    let unknown = progress(
        &api,
        user,
        &Uuid::now_v7().to_string(),
        json!({"state": "done"}),
    )
    .await;
    assert_eq!(unknown.status, 404);
    let not_an_id = progress(&api, user, "abc", json!({"state": "done"})).await;
    assert_eq!(not_an_id.status, 404);

    let mine = get(&api, user).await.json();
    assert_eq!(item_of_kind(&mine, "grammar_lesson")["state"], "pending");
    assert_eq!(etag(&get(&api, stranger).await), etag(&theirs));
}

#[tokio::test]
async fn f10_r02_rebuild_keeps_started_and_added_items_and_uses_the_minutes_once() {
    let (api, user) = ready().await;
    due_card(&api, user, "alpha").await;
    let first = get(&api, user).await;
    let body = first.json();
    let lesson = id_of(&body, "grammar_lesson").to_owned();
    let listening = id_of(&body, "listening_guided").to_owned();
    let review = id_of(&body, "vocab_review").to_owned();

    let started = progress(
        &api,
        user,
        &lesson,
        json!({"state": "in_progress", "position": {"step": "rule"}}),
    )
    .await;
    assert_eq!(started.status, 200, "{}", started.text());
    let removed = patch(
        &api,
        user,
        Some(&etag(&started)),
        json!([
            {"op": "remove", "item_id": review},
            {"op": "add", "kind": "vocab_review", "minutes": 6},
        ]),
    )
    .await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    let added = id_of(&removed.json(), "vocab_review").to_owned();

    let rebuilt = rebuild(&api, user, json!({"minutes": 45})).await;
    assert_eq!(rebuilt.status, 200, "{}", rebuilt.text());
    let after = rebuilt.json();
    let now_ids = ids(&after);
    assert!(now_ids.contains(&lesson), "the started item stays: {after}");
    assert!(now_ids.contains(&added), "the added item stays: {after}");
    assert!(
        !now_ids.contains(&review),
        "a removed item stays away: {after}"
    );
    assert!(
        !now_ids.contains(&listening) || kinds_of(&after).contains(&"listening_guided".to_owned())
    );
    assert_eq!(
        item_of_kind(&after, "grammar_lesson")["state"],
        "in_progress"
    );
    assert_eq!(
        item_of_kind(&after, "grammar_lesson")["position"]["step"],
        "rule"
    );
    every_item_once(&after);
    // The minutes of the day are used once: what stays counts against them.
    assert!(minutes_of(&after) <= 45, "{after}");
    assert_eq!(after["minutes_planned"], minutes_of(&after));
    assert!(etag(&rebuilt) > etag(&removed) || etag(&rebuilt) != etag(&removed));

    let small = rebuild(&api, user, json!({"minutes": 10})).await;
    assert_eq!(small.status, 200, "{}", small.text());
    let small_body = small.json();
    assert!(ids(&small_body).contains(&lesson));
    assert!(ids(&small_body).contains(&added));
    every_item_once(&small_body);

    let invalid = rebuild(&api, user, json!({"minutes": 3})).await;
    assert_eq!(
        errors(&invalid),
        [("minutes".to_owned(), "INVALID".to_owned())]
    );
    let unknown = rebuild(&api, user, json!({"extra": 1})).await;
    assert_eq!(unknown.status, 422);

    // The next day the minutes of the profile apply again.
    api.clock.set(at("2027-03-11T03:00:00Z"));
    let tomorrow = get(&api, user).await.json();
    assert_eq!(tomorrow["date"], "2027-03-11");
    assert!(tomorrow["minutes_planned"].as_i64().unwrap() > 10);
    assert!(minutes_of(&tomorrow) <= 45);
}

fn review_minutes(body: &Value) -> i64 {
    items(body)
        .iter()
        .filter(|item| item["kind"] == "vocab_review" || item["kind"] == "grammar_review")
        .map(|item| item["minutes"].as_i64().unwrap())
        .sum()
}

#[tokio::test]
async fn f10_r02_rebuild_after_finished_reviews_keeps_review_within_one_third() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);
    let user = Uuid::now_v7();
    for topic in ["GR-1-01", "GR-2-04", "GR-2-05", "GR-4-01"] {
        learn(&api, user, topic).await;
    }
    api.clock.advance(2 * 86_400);

    let first = get(&api, user).await.json();
    assert_eq!(review_minutes(&first), 10, "{first}");
    let reviews: Vec<String> = items(&first)
        .iter()
        .filter(|item| item["kind"] == "grammar_review")
        .map(|item| item["item_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(reviews.len(), 2, "{first}");
    for review in &reviews {
        let done = progress(&api, user, review, json!({"state": "done"})).await;
        assert_eq!(done.status, 200, "{}", done.text());
    }

    for _ in 0..2 {
        let rebuilt = rebuild(&api, user, json!({})).await;
        assert_eq!(rebuilt.status, 200, "{}", rebuilt.text());
        let after = rebuilt.json();
        assert!(review_minutes(&after) <= 45 / 3, "{after}");
        for review in &reviews {
            assert!(ids(&after).contains(review), "a done review stays: {after}");
        }
        every_item_once(&after);
    }
}

async fn studied(api: &Api, user: Uuid, kind: &str, from: &str, minutes: i64) {
    let from = at(from);
    sqlx::query(
        "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
         VALUES ($1, $2, 'phone', $3, $4, $5, $5)",
    )
    .bind(user)
    .bind(Uuid::now_v7())
    .bind(kind)
    .bind(from)
    .bind(from + Duration::minutes(minutes))
    .execute(&api.db.pool)
    .await
    .unwrap();
}

/// What the learner sees of the items, without their ids: a rebuild makes new rows.
fn plan_of(body: &Value) -> Vec<(String, i64, Value)> {
    items(body)
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().unwrap().to_owned(),
                item["minutes"].as_i64().unwrap(),
                item["target"].clone(),
            )
        })
        .collect()
}

async fn rebuild_changes_nothing(api: &Api, user: Uuid, before: &Value) {
    for _ in 0..2 {
        let rebuilt = rebuild(api, user, json!({})).await;
        assert_eq!(rebuilt.status, 200, "{}", rebuilt.text());
        let after = rebuilt.json();
        assert_eq!(plan_of(&after), plan_of(before), "{after}");
        assert_eq!(after["light"], before["light"], "{after}");
    }
}

#[tokio::test]
async fn f10_r05_rebuild_does_not_count_today_as_an_earlier_study_day() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 10);
    let user = Uuid::now_v7();
    // Listening is never "not seen", so only the third-day rule can choose it.
    studied(&api, user, "listening_practice", "2027-03-09T03:00:00Z", 10).await;

    let first = get(&api, user).await.json();
    assert_eq!(kinds_of(&first), ["grammar_lesson"]);
    rebuild_changes_nothing(&api, user, &first).await;

    api.clock.set(at("2027-03-11T03:00:00Z"));
    let second = get(&api, user).await.json();
    assert_eq!(kinds_of(&second), ["grammar_lesson"]);
    rebuild_changes_nothing(&api, user, &second).await;

    api.clock.set(at("2027-03-12T03:00:00Z"));
    let third = get(&api, user).await.json();
    assert_eq!(kinds_of(&third), ["listening_guided"]);
    assert_eq!(items(&third)[0]["reason"]["code"], "WEAK_SKILL");
    rebuild_changes_nothing(&api, user, &third).await;
}

#[tokio::test]
async fn f10_r03_study_today_does_not_cancel_the_light_session() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);

    let user = Uuid::now_v7();
    studied(&api, user, "dictation", "2027-02-28T03:00:00Z", 10).await;
    studied(&api, user, "vocabulary", "2027-03-10T02:50:00Z", 3).await;
    let body = get(&api, user).await.json();
    assert_eq!(body["light"], true, "{body}");
    assert_eq!(items(&body)[0]["reason"]["code"], "LIGHT_AFTER_BREAK");
    assert_eq!(items(&body)[0]["reason"]["params"]["days"], 9);

    // The learner's day starts at 17:00 UTC: study that began before it was yesterday's, also
    // when it went on after midnight.
    let late = Uuid::now_v7();
    studied(&api, late, "dictation", "2027-02-28T03:00:00Z", 10).await;
    studied(&api, late, "vocabulary", "2027-03-09T16:55:00Z", 10).await;
    assert_eq!(get(&api, late).await.json()["light"], false);

    let after_midnight = Uuid::now_v7();
    studied(
        &api,
        after_midnight,
        "dictation",
        "2027-02-28T03:00:00Z",
        10,
    )
    .await;
    studied(
        &api,
        after_midnight,
        "vocabulary",
        "2027-03-09T17:00:00Z",
        10,
    )
    .await;
    assert_eq!(get(&api, after_midnight).await.json()["light"], true);

    // Study from 6 to 7 March over midnight: only 8 and 9 March are without study.
    let over_midnight = Uuid::now_v7();
    studied(&api, over_midnight, "dictation", "2027-03-06T16:55:00Z", 10).await;
    assert_eq!(get(&api, over_midnight).await.json()["light"], false);

    let only_today = Uuid::now_v7();
    studied(&api, only_today, "vocabulary", "2027-03-10T02:50:00Z", 3).await;
    assert_eq!(get(&api, only_today).await.json()["light"], false);
}

#[tokio::test]
async fn f10_r03_rebuild_after_the_easy_item_keeps_the_light_session_as_it_is() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);
    let user = Uuid::now_v7();
    studied(&api, user, "dictation", "2027-02-28T03:00:00Z", 10).await;

    let first = get(&api, user).await.json();
    assert_eq!(first["light"], true);
    assert_eq!(kinds_of(&first), ["grammar_lesson"]);
    rebuild_changes_nothing(&api, user, &first).await;

    // The lesson is really learned, so the easy topic of the learner is now another one.
    let easy = get(&api, user).await.json();
    let topic = items(&easy)[0]["target"]["topic_code"].as_str().unwrap();
    learn(&api, user, topic).await;
    let done = progress(
        &api,
        user,
        id_of(&easy, "grammar_lesson"),
        json!({"state": "done"}),
    )
    .await;
    assert_eq!(done.status, 200, "{}", done.text());
    rebuild_changes_nothing(&api, user, &easy).await;
    let after = get(&api, user).await.json();
    assert_eq!(ids(&after), ids(&easy));
    assert_eq!(after["state"], "done");
}

#[tokio::test]
async fn f10_r03_rebuild_after_removing_the_easy_item_gives_another_one() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);
    let user = Uuid::now_v7();
    studied(&api, user, "dictation", "2027-02-28T03:00:00Z", 10).await;
    let first = get(&api, user).await;
    let body = first.json();
    let removed = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "remove", "item_id": id_of(&body, "grammar_lesson")}]),
    )
    .await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    let after = rebuild(&api, user, json!({})).await.json();
    assert_eq!(after["light"], true);
    assert_eq!(kinds_of(&after), ["listening_guided"]);
}

#[tokio::test]
async fn f10_r03_touching_yesterdays_session_today_keeps_yesterday_a_study_day() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);
    let user = Uuid::now_v7();
    studied(&api, user, "dictation", "2027-02-20T01:00:00Z", 10).await;
    api.clock.set(at("2027-03-09T03:00:00Z"));
    let first = get(&api, user).await;
    let body = first.json();
    assert_eq!(body["light"], true);
    let added = patch(
        &api,
        user,
        Some(&etag(&first)),
        json!([{"op": "add", "kind": "listening_guided"}]),
    )
    .await;
    assert_eq!(added.status, 200, "{}", added.text());
    let done = progress(
        &api,
        user,
        id_of(&body, "grammar_lesson"),
        json!({"state": "done"}),
    )
    .await;
    assert_eq!(done.status, 200, "{}", done.text());

    api.clock.set(at(NOW));
    let paused = progress(
        &api,
        user,
        id_of(&added.json(), "listening_guided"),
        json!({"state": "paused"}),
    )
    .await;
    assert_eq!(paused.status, 200, "{}", paused.text());
    assert_eq!(get(&api, user).await.json()["light"], false);
}

#[tokio::test]
async fn f10_r02_rebuild_before_any_get_builds_the_session() {
    let (api, user) = ready().await;
    let reply = rebuild(&api, user, json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        kinds_of(&reply.json()),
        ["listening_guided", "grammar_lesson"]
    );
    assert_eq!(api.db.count("SELECT count(*) FROM daily_sessions").await, 1);
}

#[tokio::test]
async fn f10_r07_session_numbers_week_minutes_due_words_exam_in_days() {
    let (api, user) = ready().await;
    due_card(&api, user, "alpha").await;
    due_card(&api, user, "beta").await;
    // 2027-03-10 is a Wednesday; the week of a learner in Vietnam starts on Monday at 00:00
    // there, which is 2027-03-07 17:00 UTC.
    let spans: [(OffsetDateTime, OffsetDateTime); 3] = [
        (
            datetime!(2027-03-07 16:00 UTC),
            datetime!(2027-03-07 16:50 UTC),
        ),
        (
            datetime!(2027-03-07 16:50 UTC),
            datetime!(2027-03-07 17:10 UTC),
        ),
        (
            datetime!(2027-03-09 01:00 UTC),
            datetime!(2027-03-09 01:30 UTC),
        ),
    ];
    for (from, to) in spans {
        sqlx::query(
            "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
             VALUES ($1, $2, 'phone', 'dictation', $3, $4, $4)",
        )
        .bind(user)
        .bind(Uuid::now_v7())
        .bind(from)
        .bind(to)
        .execute(&api.db.pool)
        .await
        .unwrap();
    }
    let mut profile = FakeIdentity::profile_of(1, VN, 45);
    profile.exam_date = Some(date!(2027 - 03 - 20));
    api.identity.answer(profile);
    let body = get(&api, user).await.json();
    let queue = api.get_as(user, "/api/v1/reviews/queue").await.json();
    assert!(queue["due_count"].as_i64().unwrap() > 0);
    assert_eq!(body["due_words"], queue["due_count"]);
    assert_eq!(body["exam_in_days"], 10);
    // 10 minutes after the Monday boundary plus 30 minutes on Tuesday.
    assert_eq!(body["minutes_this_week"], 40);

    // The same instant for a learner in New York: the week began on Monday at 05:00 UTC, so the
    // first two spans are in the week before.
    let newyork = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
         VALUES ($1, $2, 'phone', 'dictation', $3, $4, $4)",
    )
    .bind(newyork)
    .bind(Uuid::now_v7())
    .bind(datetime!(2027-03-08 04:00 UTC))
    .bind(datetime!(2027-03-08 05:20 UTC))
    .execute(&api.db.pool)
    .await
    .unwrap();
    api.identity
        .answer(FakeIdentity::profile_of(1, "America/New_York", 45));
    let ny = get(&api, newyork).await.json();
    assert_eq!(ny["minutes_this_week"], 20);
    assert_eq!(ny["exam_in_days"], Value::Null);

    // A past exam date is not a count of days.
    let late = Uuid::now_v7();
    let mut past = FakeIdentity::profile_of(1, VN, 45);
    past.exam_date = Some(date!(2027 - 03 - 01));
    api.identity.answer(past);
    assert_eq!(get(&api, late).await.json()["exam_in_days"], Value::Null);

    // The day of the exam is day 0.
    let today = Uuid::now_v7();
    let mut same = FakeIdentity::profile_of(1, VN, 45);
    same.exam_date = Some(date!(2027 - 03 - 10));
    api.identity.answer(same);
    assert_eq!(get(&api, today).await.json()["exam_in_days"], 0);
}

#[tokio::test]
async fn f10_r02_profile_updated_event_marks_the_copy_stale_and_a_duplicate_event_is_ignored() {
    let (api, user) = ready().await;
    get(&api, user).await;
    assert_eq!(api.identity.calls(), 1);
    get(&api, user).await;
    assert_eq!(
        api.identity.calls(),
        1,
        "a fresh copy is used without asking"
    );

    let stale = |api: &Api| {
        let pool = api.db.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT stale FROM learner_profiles WHERE user_id = $1")
                .bind(user)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert!(!stale(&api).await);

    let event = Uuid::now_v7();
    let payload = json!({"user_id": user, "version": 2, "changed_fields": ["tz"]});
    let message = delivery(PROFILE_SUBJECT, event, Some(user), &payload);
    let first = handle_delivery(
        &api.db.pool,
        "learning-profile",
        &message,
        &ProfileHandler,
        &context(),
    )
    .await
    .unwrap();
    let second = handle_delivery(
        &api.db.pool,
        "learning-profile",
        &message,
        &ProfileHandler,
        &context(),
    )
    .await
    .unwrap();
    assert_eq!((first, second), (Outcome::Processed, Outcome::Duplicate));
    assert!(stale(&api).await);

    get(&api, user).await;
    assert_eq!(api.identity.calls(), 2, "a stale copy is asked for again");
    assert!(!stale(&api).await);

    // An event about another learner than the header names is not applied.
    let other = Uuid::now_v7();
    let wrong = delivery(
        PROFILE_SUBJECT,
        Uuid::now_v7(),
        Some(other),
        &json!({"user_id": user}),
    );
    let outcome = handle_delivery(
        &api.db.pool,
        "learning-profile",
        &wrong,
        &ProfileHandler,
        &context(),
    )
    .await;
    assert!(outcome.is_err() || outcome.unwrap() != Outcome::Processed);
    assert!(!stale(&api).await);
}

#[tokio::test]
async fn f10_r02_an_unreachable_identity_gives_the_default_day() {
    let api = Api::new().await;
    standard(&api).await;
    api.identity.down(true);
    let user = Uuid::now_v7();
    let reply = get(&api, user).await;
    let body = reply.json();
    assert_eq!(body["date"], "2027-03-10");
    assert_eq!(body["minutes_planned"], 15);
    assert_eq!(NOW, "2027-03-10T03:00:00Z");
}

#[test]
fn f10_r02_contract_paths_served() {
    let served = learning::api::route_paths();
    for path in [
        "/api/v1/daily-session",
        "/api/v1/daily-session/items/{item_id}/progress",
        "/api/v1/daily-session/rebuild",
        "/api/v1/grammar/today",
        "/api/v1/grammar/topics",
        "/api/v1/grammar/order",
        "/api/v1/grammar/search",
    ] {
        assert!(served.contains(&path), "{path} is not served");
    }
    for path in ["/api/v1/study-plan", "/api/v1/guided-sessions"] {
        assert!(!served.contains(&path), "{path} is served by this unit");
    }
}
