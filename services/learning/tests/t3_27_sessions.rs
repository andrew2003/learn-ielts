//! Learning a collocation step by step, and meeting it again (F07-R23 to R26).

use std::collections::BTreeSet;

use learning::store::reviews::{self, Item, NewReview};
use learning::vocab::{Game, Memory, Rating};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{api, errors, key, make, post};
use crate::support::collocations::{
    SESSIONS, add, answer, answer_body, answers_of, items, learn, send, start, verb_noun,
};

const QUEUE: &str = "/api/v1/reviews/queue";
const DAY: i64 = 24 * 60 * 60;

/// Moves the clock to 9 in the morning of the next day at UTC+07:00, so that a test does not
/// cross midnight by itself.
fn next_morning(api: &Api) {
    let now = api.now().unix_timestamp();
    let ahead = (2 * 3600 - now.rem_euclid(DAY)).rem_euclid(DAY);
    api.clock.advance(if ahead == 0 { DAY } else { ahead });
}

async fn morning() -> Api {
    let api = api().await;
    next_morning(&api);
    api
}

fn id_of(value: &Value) -> Uuid {
    value["id"].as_str().unwrap().parse().unwrap()
}

/// `(game, rating, memory, op_id)` of the reviews of a phrase, in order.
async fn log_of(api: &Api, card: &Value) -> Vec<(String, String, String, Uuid)> {
    sqlx::query_as(
        "SELECT game, rating, memory, op_id FROM reviews WHERE card_id = $1 \
         ORDER BY reviewed_at, op_id",
    )
    .bind(id_of(card))
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn use_due(api: &Api, card: &Value) -> OffsetDateTime {
    sqlx::query_scalar("SELECT due_at FROM card_memories WHERE card_id = $1 AND memory = 'use'")
        .bind(id_of(card))
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

fn step_of(result: &Value) -> &str {
    result["next"]["step"].as_str().unwrap()
}

#[tokio::test]
async fn f07_r23_a_phrase_goes_through_the_steps() {
    let api = morning().await;
    let user = Uuid::now_v7();
    let mut body = verb_noun("make progress");
    body["example"] = json!("We made good progress.");
    body["wrong_pairing"] = json!("do progress");
    let card = add(&api, user, body).await;

    let (session, same) = tokio::join!(start(&api, user), start(&api, user));
    assert_eq!(session, same, "two calls at once make one session");
    assert_eq!(
        (&session["new_count"], &session["revisit_count"]),
        (&json!(1), &json!(0))
    );
    let notice = items(&session)[0].clone();
    assert_eq!(
        notice,
        json!({
            "collocation_id": card["id"],
            "step": "notice",
            "is_new": true,
            "pattern": "verb_noun",
            "l1_match": "unknown",
            "meaning": {"vi": "ý là make progress", "en": null},
            "phrase": "make progress",
            "sentence": "We made good progress.",
            "choices": [],
        })
    );

    let result = answer(&api, user, &session, &notice, "").await;
    assert_eq!(result["correct"], true);
    assert_eq!(result["accepted"], json!([]));
    assert_eq!(result["session_done"], false);
    let contrast = result["next"].clone();
    assert_eq!(contrast["step"], "contrast");
    assert_eq!(
        (&contrast["phrase"], &contrast["sentence"]),
        (&Value::Null, &Value::Null)
    );
    let choices: BTreeSet<(String, bool)> = contrast["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| {
            (
                choice["text"].as_str().unwrap().to_owned(),
                choice["correct"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        choices,
        BTreeSet::from([
            ("make progress".to_owned(), true),
            ("do progress".to_owned(), false)
        ])
    );

    // The learner leaves and comes back: the same session at the same step.
    let resumed = start(&api, user).await;
    assert_eq!(resumed["id"], session["id"]);
    assert_eq!(items(&resumed), std::slice::from_ref(&contrast));

    let wrong_step = answer_body(&notice, "");
    let refused = send(&api, user, &session, &wrong_step).await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (409, "WRONG_STEP")
    );

    let body = answer_body(&contrast, "do progress");
    let result = send(&api, user, &session, &body).await.json();
    assert_eq!(result["correct"], false);
    assert_eq!(result["accepted"], json!(["make progress"]));
    let recall = result["next"].clone();
    assert_eq!(recall["step"], "recall");
    assert_eq!(recall["phrase"], Value::Null);
    assert_eq!(recall["sentence"], "We ____ good ____.");
    let op: Uuid = body["op_id"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        log_of(&api, &card).await,
        [("flashcard".into(), "again".into(), "read".into(), op)]
    );

    // The same answer sent again, with a new key: nothing is written twice.
    let body = answer_body(&recall, "progress");
    let first = send(&api, user, &session, &body).await;
    let second = send(&api, user, &session, &body).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(second.json(), first.json());
    assert_eq!(first.json()["correct"], false);
    assert_eq!(step_of(&first.json()), "recall");
    assert_eq!(log_of(&api, &card).await.len(), 2);

    let result = answer(&api, user, &session, &recall, "Make progress.").await;
    assert_eq!(result["correct"], true);
    let produce = result["next"].clone();
    assert_eq!(produce["step"], "produce");
    assert_eq!(produce["phrase"], "make progress");
    assert_eq!(produce["sentence"], Value::Null);

    let result = answer(&api, user, &session, &produce, "I like it.").await;
    assert_eq!(
        (&result["correct"], &result["feedback"]),
        (&json!(false), &json!("PHRASE_MISSING"))
    );
    assert_eq!(step_of(&result), "produce");
    let result = answer(
        &api,
        user,
        &session,
        &produce,
        "She is making great progress.",
    )
    .await;
    assert_eq!(
        (&result["correct"], &result["next"], &result["session_done"]),
        (&json!(true), &Value::Null, &json!(true))
    );

    let done = api
        .get_as(
            user,
            &format!("/api/v1/collocations/{}", card["id"].as_str().unwrap()),
        )
        .await
        .json();
    assert_eq!(done["step"], "done");
    assert_eq!(
        done["contexts"][1]["sentence"],
        "She is making great progress."
    );
    assert_eq!(done["contexts"][1]["source_kind"], "manual");

    let nothing = start(&api, user).await;
    assert_eq!(
        nothing,
        json!({"id": null, "items": [], "new_count": 0, "revisit_count": 0})
    );

    // Met again when it is due, with another sentence each time.
    api.clock.advance(30 * DAY);
    let again = start(&api, user).await;
    assert_ne!(again["id"], session["id"]);
    assert_eq!(
        (&again["new_count"], &again["revisit_count"]),
        (&json!(0), &json!(1))
    );
    let revisit = items(&again)[0].clone();
    assert_eq!(revisit["step"], "revisit");
    assert_eq!(revisit["is_new"], false);
    assert_eq!(revisit["phrase"], Value::Null);
    let reps: i32 =
        sqlx::query_scalar("SELECT reps FROM card_memories WHERE card_id = $1 AND memory = 'use'")
            .bind(id_of(&card))
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    let blanked = ["We ____ good ____.", "She is ____ great ____."];
    assert_eq!(
        revisit["sentence"],
        blanked[usize::try_from(reps).unwrap() % 2]
    );
    let result = answer(&api, user, &again, &revisit, "do progress").await;
    assert_eq!(
        (&result["correct"], &result["next"], &result["session_done"]),
        (&json!(false), &Value::Null, &json!(true))
    );
    assert_eq!(result["accepted"], json!(["make progress"]));
    let last = log_of(&api, &card).await.pop().unwrap();
    assert_eq!((last.1.as_str(), last.2.as_str()), ("again", "use"));

    for body in [
        json!({}),
        json!({"op_id": "x", "collocation_id": card["id"], "step": "recall", "value": ""}),
        json!({"op_id": Uuid::now_v7(), "collocation_id": card["id"], "step": "x", "value": ""}),
        json!({"op_id": Uuid::now_v7(), "collocation_id": card["id"], "step": "recall",
               "value": "x".repeat(501)}),
    ] {
        let reply = send(&api, user, &again, &body).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
    }
    let unknown = format!("{SESSIONS}/{}/answers", Uuid::now_v7());
    let reply = post(&api, user, &unknown, &answer_body(&revisit, "")).await;
    assert_eq!(reply.status, 404);
    let reply = api
        .post_as(user, &answers_of(&again), &answer_body(&revisit, ""), None)
        .await;
    assert_eq!(reply.status, 400);
}

#[tokio::test]
async fn f07_r24_the_whole_phrase_is_asked() {
    let api = morning().await;
    let user = Uuid::now_v7();
    let mut body = verb_noun("make a decision");
    body["example"] = json!("They made a decision quickly.");
    body["variants"] = json!(["take a decision"]);
    add(&api, user, body).await;

    let session = start(&api, user).await;
    let contrast = answer(&api, user, &session, &items(&session)[0], "").await["next"].clone();
    assert_eq!(contrast["choices"], json!([]));
    let result = answer(&api, user, &session, &contrast, "").await;
    assert_eq!(result["correct"], true, "nothing to choose from");
    let recall = result["next"].clone();
    assert_eq!(recall["phrase"], Value::Null);
    assert_eq!(recall["sentence"], "They ____ a ____ quickly.");

    for (typed, feedback) in [
        ("decision", Value::Null),
        ("make", Value::Null),
        ("make a decison", json!("CLOSE_SPELLING")),
        ("mkae a decision", json!("CLOSE_SPELLING")),
    ] {
        let result = answer(&api, user, &session, &recall, typed).await;
        assert_eq!(result["correct"], false, "{typed}");
        assert_eq!(result["feedback"], feedback, "{typed}");
        assert_eq!(
            result["accepted"],
            json!(["make a decision", "take a decision"])
        );
        assert_eq!(step_of(&result), "recall");
    }
    let result = answer(&api, user, &session, &recall, " Take a  decision! ").await;
    assert_eq!(result["correct"], true);
    assert_eq!(result["feedback"], Value::Null);
    assert_eq!(step_of(&result), "produce");
}

/// Reviews of word cards today, so that they count as words started today.
async fn words_started(api: &Api, user: Uuid, count: usize) {
    let now = api.now();
    let at = now.replace_nanosecond(0).unwrap();
    let mut items = Vec::new();
    for number in 0..count {
        let card = make(api, user, json!({"headword": format!("zz{number}")})).await;
        items.push(Item::Review(NewReview {
            op_id: Uuid::now_v7(),
            card_id: id_of(&card),
            memory: Memory::Read,
            game: Game::Flashcard,
            rating: Rating::Good,
            elapsed_ms: 1000,
            reviewed_at: at,
        }));
    }
    let mut tx = api.db.pool.begin().await.unwrap();
    reviews::record(&mut tx, user, &items, now).await.unwrap();
    tx.commit().await.unwrap();
}

fn count(session: &Value) -> usize {
    items(session).len()
}

#[tokio::test]
async fn f07_r25_no_shared_verb_or_topic_and_three_a_day() {
    let api = morning().await;

    let user = Uuid::now_v7();
    add(&api, user, verb_noun("make progress")).await;
    api.clock.advance(1);
    add(&api, user, verb_noun("Make a decision")).await;
    let session = start(&api, user).await;
    assert_eq!(count(&session), 1);
    assert_eq!(items(&session)[0]["phrase"], "make progress");

    let user = Uuid::now_v7();
    for (phrase, pattern, topic) in [
        ("heavy rain", "adj_noun", Some("environment")),
        ("cut emissions", "verb_noun", Some("environment")),
        // The first word of an adjective phrase is not a verb.
        ("heavy traffic", "adj_noun", None),
    ] {
        let mut body = json!({"phrase": phrase, "pattern": pattern, "meaning_vi": "n"});
        if let Some(topic) = topic {
            body["topic"] = json!(topic);
        }
        add(&api, user, body).await;
        api.clock.advance(1);
    }
    let session = start(&api, user).await;
    let chosen: Vec<&str> = items(&session)
        .iter()
        .map(|item| item["phrase"].as_str().unwrap())
        .collect();
    assert_eq!(chosen, ["heavy rain", "heavy traffic"]);

    let user = Uuid::now_v7();
    for phrase in [
        "make progress",
        "take part",
        "pay attention",
        "do harm",
        "keep fit",
    ] {
        add(&api, user, verb_noun(phrase)).await;
        api.clock.advance(1);
    }
    let one = post(&api, user, SESSIONS, &json!({"limit": 1})).await;
    assert_eq!(count(&one.json()), 1);
    // The open session is given back; three a day are started however often it is asked.
    let session = start(&api, user).await;
    assert_eq!(count(&session), 1);
    learn(&api, user, &session, &items(&session)[0], "make progress").await;
    let session = start(&api, user).await;
    assert_eq!(count(&session), 2);
    for item in items(&session).to_vec() {
        let phrase = item["phrase"].as_str().unwrap().to_owned();
        learn(&api, user, &session, &item, &phrase).await;
    }
    assert_eq!(start(&api, user).await["id"], Value::Null);
    next_morning(&api);
    let session = start(&api, user).await;
    assert_eq!(session["new_count"], 2);

    for limit in [json!(0), json!(21), json!("1")] {
        let reply = post(&api, user, SESSIONS, &json!({"limit": limit})).await;
        assert_eq!(errors(&reply)[0].0, "limit");
    }

    let user = Uuid::now_v7();
    words_started(&api, user, 9).await;
    for phrase in ["make progress", "take part", "pay attention"] {
        add(&api, user, verb_noun(phrase)).await;
    }
    assert_eq!(count(&start(&api, user).await), 1);
}

#[tokio::test]
async fn f07_r24_different_from_vietnamese_comes_first() {
    let api = morning().await;
    let user = Uuid::now_v7();
    let mut cards = Vec::new();
    for (phrase, l1) in [
        ("take part", "same"),
        ("pay attention", "unknown"),
        ("make progress", "different"),
    ] {
        let mut body = verb_noun(phrase);
        body["l1_match"] = json!(l1);
        cards.push(add(&api, user, body).await);
        api.clock.advance(1);
    }
    let session = start(&api, user).await;
    let order: Vec<&str> = items(&session)
        .iter()
        .map(|item| item["l1_match"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["different", "unknown", "same"]);
    for item in items(&session).to_vec() {
        let phrase = item["phrase"].as_str().unwrap().to_owned();
        learn(&api, user, &session, &item, &phrase).await;
    }
    // The same answers on the same day: the one unlike Vietnamese comes back sooner.
    let (same, different) = (&cards[0], &cards[2]);
    assert!(use_due(&api, different).await < use_due(&api, same).await);
    // A review from a device keeps that rule.
    let before = use_due(&api, different).await;
    let sync = json!({"items": [{
        "op_id": Uuid::now_v7(), "card_id": different["id"], "memory": "use", "game": "flashcard",
        "rating": "good", "elapsed_ms": 1, "reviewed_at": "2026-01-01T00:00:00Z",
    }, {
        "op_id": Uuid::now_v7(), "card_id": same["id"], "memory": "use", "game": "flashcard",
        "rating": "good", "elapsed_ms": 1, "reviewed_at": "2026-01-01T00:00:00Z",
    }]});
    let reply = api
        .post_as(user, "/api/v1/sync/reviews", &sync, Some(&key()))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_ne!(use_due(&api, different).await, before);
    assert!(use_due(&api, different).await < use_due(&api, same).await);
}

/// Word cards with a sentence, reviewed `days` ago.
async fn learned_words(api: &Api, user: Uuid, words: &[&str], days: i64) -> Vec<Uuid> {
    let now = api.now().replace_nanosecond(0).unwrap();
    let mut ids = Vec::new();
    let mut items = Vec::new();
    for headword in words {
        let context = json!({"sentence": format!("A {headword} here."), "source_kind": "manual"});
        let card = make(
            api,
            user,
            json!({"headword": headword, "meaning_vi": "n", "context": context}),
        )
        .await;
        ids.push(id_of(&card));
        for memory in [Memory::Read, Memory::Listen] {
            items.push(Item::Review(NewReview {
                op_id: Uuid::now_v7(),
                card_id: id_of(&card),
                memory,
                game: Game::Flashcard,
                rating: Rating::Good,
                elapsed_ms: 1000,
                reviewed_at: now - Duration::days(days),
            }));
        }
    }
    let mut tx = api.db.pool.begin().await.unwrap();
    reviews::record(&mut tx, user, &items, now).await.unwrap();
    tx.commit().await.unwrap();
    ids
}

/// Every page of the queue, reviewing nothing: the first page holds the oldest.
async fn queue(api: &Api, user: Uuid) -> Vec<Value> {
    let reply = api.get_as(user, &format!("{QUEUE}?games=true")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["items"].as_array().unwrap().clone()
}

fn of_card<'a>(queue: &'a [Value], card: &Value) -> Vec<&'a Value> {
    queue
        .iter()
        .filter(|item| item["card_id"] == card["id"])
        .collect()
}

#[tokio::test]
async fn f07_r26_collocations_reach_the_queue_only_after_the_steps() {
    let api = morning().await;
    let user = Uuid::now_v7();
    let words = [
        "cat", "curator", "record", "gallery", "exhibit", "statue", "canvas", "easel",
    ];
    let mut body = verb_noun("make progress");
    body["example"] = json!("We made good progress.");
    let card = add(&api, user, body).await;
    assert_eq!(of_card(&queue(&api, user).await, &card).len(), 0);

    let session = start(&api, user).await;
    let item = items(&session)[0].clone();
    let contrast = answer(&api, user, &session, &item, "").await["next"].clone();
    let recall = answer(&api, user, &session, &contrast, "").await["next"].clone();
    // Reviewed already, but its steps are not finished.
    assert_eq!(of_card(&queue(&api, user).await, &card).len(), 0);
    learn(&api, user, &session, &recall, "make progress").await;
    assert_eq!(of_card(&queue(&api, user).await, &card).len(), 0, "not due");

    api.clock.advance(30 * DAY);
    learned_words(&api, user, &words, 1).await;
    // Nine cards are not eight words: games count words only, and there are eight.
    let due = queue(&api, user).await;
    let phrase = of_card(&due, &card);
    let memories: BTreeSet<&str> = phrase
        .iter()
        .map(|item| item["memory"].as_str().unwrap())
        .collect();
    assert_eq!(memories, BTreeSet::from(["read", "use"]));
    for item in &phrase {
        assert_eq!(item["game"], "flashcard");
        assert_eq!(item["kind"], "collocation");
        assert_eq!(item["face"]["headword"], "make progress");
        assert!(
            ["We made good progress.", "I make progress every day."]
                .contains(&item["face"]["sentence"].as_str().unwrap()),
            "{item}"
        );
        assert_eq!(item["choices"], json!([]));
    }
    for item in &due {
        if item["card_id"] != card["id"] {
            assert_eq!(item["kind"], "word");
        }
    }

    let round = post(
        &api,
        user,
        "/api/v1/games/patch_sentence/rounds",
        &json!({"size": 20}),
    )
    .await;
    assert_eq!(round.status, 200, "{}", round.text());
    let round = round.json();
    assert_eq!(items(&round).len(), 8);
    assert!(!round.to_string().contains("progress"), "{round}");
}

#[tokio::test]
async fn f07_r23_deleted_and_suspended_phrases_are_skipped() {
    let api = morning().await;
    let user = Uuid::now_v7();
    let first = add(&api, user, verb_noun("make progress")).await;
    api.clock.advance(1);
    add(&api, user, verb_noun("take part")).await;
    let session = start(&api, user).await;
    let both = items(&session).to_vec();

    let gone = format!(
        "/api/v1/collocations/{}?revision={}",
        first["id"].as_str().unwrap(),
        first["revision"]
    );
    let reply = api.delete_as(user, &gone, Some(&key())).await;
    assert_eq!(reply.status, 204, "{}", reply.text());
    let resumed = start(&api, user).await;
    assert_eq!(resumed["id"], session["id"]);
    assert_eq!(items(&resumed), &both[1..]);
    let reply = send(&api, user, &session, &answer_body(&both[0], "")).await;
    assert_eq!(reply.status, 404, "{}", reply.text());

    // The session is over when what is left of it is done.
    let mut item = both[1].clone();
    loop {
        let value = match item["step"].as_str().unwrap() {
            "produce" => "I take part.",
            "recall" => "take part",
            _ => "",
        };
        let result = answer(&api, user, &session, &item, value).await;
        if result["next"].is_null() {
            assert_eq!(result["session_done"], true);
            break;
        }
        item = result["next"].clone();
    }
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collocation_sessions WHERE finished_at IS NULL")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(open, 0);
}

async fn answers_kept(api: &Api, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM collocation_answers WHERE user_id = $1")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f07_r24_a_typed_answer_with_a_control_character_is_refused() {
    let api = morning().await;
    let user = Uuid::now_v7();
    let mut body = verb_noun("make progress");
    body["wrong_pairing"] = json!("do progress");
    add(&api, user, body).await;
    let session = start(&api, user).await;
    let contrast = answer(&api, user, &session, &items(&session)[0], "").await["next"].clone();
    assert_eq!(contrast["step"], "contrast");

    let bad = "make\u{0}progress";
    let reply = send(&api, user, &session, &answer_body(&contrast, bad)).await;
    assert_eq!(errors(&reply), [("value".to_owned(), "INVALID".to_owned())]);
    let kept = answers_kept(&api, user).await;
    let recall = answer(&api, user, &session, &contrast, "make progress").await["next"].clone();
    assert_eq!(recall["step"], "recall");
    assert_eq!(answers_kept(&api, user).await, kept + 1);

    for bad in [bad, "make\u{1b}progress", "make progress\u{7f}"] {
        let reply = send(&api, user, &session, &answer_body(&recall, bad)).await;
        assert_eq!(errors(&reply), [("value".to_owned(), "INVALID".to_owned())]);
    }
    assert_eq!(answers_kept(&api, user).await, kept + 1, "nothing written");
    let result = answer(&api, user, &session, &recall, "make\tprogress").await;
    assert_eq!(result["correct"], true, "a tab is only a space");
    assert_eq!(step_of(&result), "produce");
}
