//! Today's review queue and the game rounds (F07-R03, R04, R09, R12).

use std::collections::{BTreeMap, BTreeSet};

use learning::store::reviews::{self, Item, NewReview};
use learning::vocab::card::Origin;
use learning::vocab::{Game, Memory, Rating};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{api, key, post, refused};
use crate::support::vocab::{insert, new_card};

const QUEUE: &str = "/api/v1/reviews/queue";
const DAY: i64 = 24 * 60 * 60;

/// Moves the clock to this time of day at UTC+07:00, on the next such day.
fn at_local(api: &Api, hour: i64, minute: i64, second: i64) {
    let now = api.now().unix_timestamp();
    let wanted = (hour * 3600 + minute * 60 + second - 7 * 3600).rem_euclid(DAY);
    let ahead = (wanted - now.rem_euclid(DAY)).rem_euclid(DAY);
    api.clock.advance(ahead);
}

fn instant(api: &Api) -> OffsetDateTime {
    let now = api.now();
    now.replace_nanosecond(now.nanosecond() / 1000 * 1000)
        .unwrap()
}

async fn add(api: &Api, user: Uuid, headword: &str, origin: Origin) -> Uuid {
    let mut card = new_card(user, headword);
    card.origin = origin;
    let id = card.id;
    insert(&api.db.pool, &card).await;
    id
}

async fn cards(api: &Api, user: Uuid, count: usize) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for number in 0..count {
        ids.push(add(api, user, &format!("word{number:03}"), Origin::Manual).await);
    }
    ids
}

/// Records reviews of these memories `days_ago` days before now.
async fn reviewed(
    api: &Api,
    user: Uuid,
    memories: &[(Uuid, Memory)],
    rating: Rating,
    days_ago: i64,
) {
    let at = instant(api) - Duration::days(days_ago);
    let items: Vec<Item> = memories
        .iter()
        .map(|(card_id, memory)| {
            Item::Review(NewReview {
                op_id: Uuid::now_v7(),
                card_id: *card_id,
                memory: *memory,
                game: Game::Flashcard,
                rating,
                elapsed_ms: 1000,
                reviewed_at: at,
            })
        })
        .collect();
    let mut tx = api.db.pool.begin().await.unwrap();
    let outcome = reviews::record(&mut tx, user, &items, instant(api))
        .await
        .unwrap();
    assert_eq!(outcome.applied.len(), items.len());
    tx.commit().await.unwrap();
}

/// Both memories of each card, reviewed well `days_ago` days ago.
async fn learned(api: &Api, user: Uuid, ids: &[Uuid], days_ago: i64) {
    let memories: Vec<(Uuid, Memory)> = ids
        .iter()
        .flat_map(|id| [(*id, Memory::Read), (*id, Memory::Listen)])
        .collect();
    reviewed(api, user, &memories, Rating::Good, days_ago).await;
}

async fn queue(api: &Api, user: Uuid, query: &str) -> Value {
    let reply = api.get_as(user, &format!("{QUEUE}{query}")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn items(queue: &Value) -> &[Value] {
    queue["items"].as_array().unwrap()
}

fn card_of(item: &Value) -> Uuid {
    item["card_id"].as_str().unwrap().parse().unwrap()
}

fn memory_of(item: &Value) -> Memory {
    Memory::parse(item["memory"].as_str().unwrap()).unwrap()
}

fn counts(queue: &Value) -> (i64, i64, i64, i64) {
    let number = |name: &str| queue[name].as_i64().unwrap();
    (
        number("due_count"),
        number("new_count"),
        number("spread_days"),
        number("estimated_minutes"),
    )
}

fn no_card_twice_in_a_row(queue: &Value) {
    for pair in items(queue).windows(2) {
        assert_ne!(pair[0]["card_id"], pair[1]["card_id"], "{queue}");
    }
}

#[tokio::test]
async fn f07_r03_ten_days_off_is_spread() {
    let api = api().await;
    at_local(&api, 12, 0, 0);
    let user = Uuid::now_v7();
    let ids = cards(&api, user, 150).await;
    learned(&api, user, &ids, 12).await;

    let today = queue(&api, user, "").await;
    assert_eq!(counts(&today), (60, 0, 5, 30));
    assert_eq!(items(&today).len(), 20);
    no_card_twice_in_a_row(&today);
    assert_eq!(counts(&queue(&api, user, "?minutes=10").await).0, 20);

    let mut seen = BTreeSet::new();
    for _ in 0..3 {
        let page = queue(&api, user, "").await;
        let memories: Vec<(Uuid, Memory)> = items(&page)
            .iter()
            .map(|item| (card_of(item), memory_of(item)))
            .collect();
        assert!(memories.iter().all(|memory| seen.insert(*memory)));
        api.clock.advance(1);
        reviewed(&api, user, &memories, Rating::Good, 0).await;
    }
    assert_eq!(seen.len(), 60);
    let done = queue(&api, user, "").await;
    assert_eq!(counts(&done), (0, 0, 5, 0));
    assert_eq!(items(&done), [] as [Value; 0]);

    api.clock.advance(DAY);
    assert_eq!(counts(&queue(&api, user, "").await), (60, 0, 4, 30));

    assert_eq!(counts(&queue(&api, Uuid::now_v7(), "").await), (0, 0, 0, 0));
    for query in ["?minutes=0", "?minutes=181", "?minutes=x", "?games=1"] {
        let reply = api.get_as(user, &format!("{QUEUE}{query}")).await;
        assert_eq!(reply.status, 422, "{query}");
    }
}

#[tokio::test]
async fn f07_r03_ten_new_words_a_day() {
    let api = api().await;
    at_local(&api, 23, 59, 0);
    let user = Uuid::now_v7();
    let ids = cards(&api, user, 30).await;

    let first = queue(&api, user, "?games=true").await;
    assert_eq!(counts(&first), (0, 10, 0, 10));
    assert_eq!(items(&first).len(), 20);
    no_card_twice_in_a_row(&first);
    for item in items(&first) {
        assert_eq!(
            (&item["is_new"], &item["game"]),
            (&json!(true), &json!("flashcard"))
        );
    }
    let words: BTreeSet<Uuid> = items(&first).iter().map(card_of).collect();
    assert_eq!(
        words,
        ids[..10].iter().copied().collect(),
        "the oldest first"
    );

    let started: Vec<(Uuid, Memory)> = ids[..4].iter().map(|id| (*id, Memory::Read)).collect();
    reviewed(&api, user, &started, Rating::Good, 0).await;
    let after = queue(&api, user, "").await;
    // The other memory of a word started today is still to do.
    assert_eq!(counts(&after), (4, 6, 0, 8));
    assert_eq!(items(&after).len(), 16);
    let rest: BTreeSet<Uuid> = items(&after)[..4].iter().map(card_of).collect();
    assert_eq!(rest, ids[..4].iter().copied().collect());

    // Midnight at UTC+07:00 starts a new study day.
    api.clock.advance(61);
    let next = queue(&api, user, "").await;
    assert_eq!((counts(&next).0, counts(&next).1), (4, 10));

    let other = Uuid::now_v7();
    let old = cards(&api, other, 4).await;
    learned(&api, other, &old, 12).await;
    for number in 0..30 {
        add(&api, other, &format!("fresh{number}"), Origin::Manual).await;
    }
    assert_eq!(counts(&queue(&api, other, "").await).1, 10);
    // Five minutes: eight reviews take four, which leaves room for one word.
    assert_eq!(
        counts(&queue(&api, other, "?minutes=5").await),
        (8, 1, 0, 5)
    );
    assert_eq!(counts(&queue(&api, other, "?minutes=1").await).1, 0);
}

#[tokio::test]
async fn f07_r12_error_words_come_first_and_known_ones_never() {
    let api = api().await;
    at_local(&api, 12, 0, 0);
    let user = Uuid::now_v7();
    let deck_new = add(&api, user, "from-a-list", Origin::Deck).await;
    api.clock.advance(1);
    let plain_new = add(&api, user, "plain-new", Origin::Manual).await;
    api.clock.advance(1);
    let error_new = add(&api, user, "error-new", Origin::Error).await;
    let plain_due = add(&api, user, "plain-due", Origin::Manual).await;
    let error_due = add(&api, user, "error-due", Origin::Error).await;
    let noted_due = add(&api, user, "noted-due", Origin::Manual).await;
    let known = add(&api, user, "known", Origin::Error).await;
    let suspended = add(&api, user, "suspended", Origin::Error).await;
    let context = json!({"sentence": "I got it wrong.", "source_kind": "error"});
    let reply = post(
        &api,
        user,
        &format!("/api/v1/cards/{noted_due}/contexts"),
        &context,
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    learned(&api, user, &[plain_due], 40).await;
    learned(&api, user, &[error_due], 12).await;
    learned(&api, user, &[noted_due, known], 11).await;
    for (card, state) in [(known, "known"), (suspended, "suspended")] {
        let path = format!("/api/v1/cards/{card}/state");
        assert_eq!(
            post(&api, user, &path, &json!({"state": state}))
                .await
                .status,
            200
        );
    }

    let today = queue(&api, user, "").await;
    let mut order = Vec::new();
    for item in items(&today) {
        if !order.contains(&card_of(item)) {
            order.push(card_of(item));
        }
    }
    assert_eq!(
        order,
        [
            error_due, noted_due, plain_due, error_new, plain_new, deck_new
        ]
    );
    assert_eq!(items(&today).len(), 12);
    no_card_twice_in_a_row(&today);
    let face = &items(&today)
        .iter()
        .find(|item| card_of(item) == noted_due)
        .unwrap()["face"];
    assert_eq!(face["sentence"], "I got it wrong.");

    // A forgotten word comes back before everything else.
    reviewed(&api, user, &[(plain_due, Memory::Read)], Rating::Again, 0).await;
    let again = queue(&api, user, "").await;
    assert_eq!(card_of(&items(&again)[0]), plain_due);
    assert_eq!(memory_of(&items(&again)[0]), Memory::Read);
}

#[tokio::test]
async fn f07_r09_next_due_matches_what_sync_would_do() {
    let api = api().await;
    at_local(&api, 12, 0, 0);
    let user = Uuid::now_v7();
    let ids = cards(&api, user, 4).await;
    learned(&api, user, &ids, 5).await;
    let mut new_cards = Vec::new();
    for number in 0..4 {
        new_cards.push(add(&api, user, &format!("new{number}"), Origin::Manual).await);
    }
    sqlx::query("UPDATE cards SET meaning_vi = 'nghia' WHERE id = $1")
        .bind(ids[0])
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO card_fields (card_id, user_id, field, source) \
         VALUES ($1, $2, 'meaning_vi', 'ai'), ($1, $2, 'pos', 'original')",
    )
    .bind(ids[0])
    .bind(user)
    .execute(&api.db.pool)
    .await
    .unwrap();

    let today = queue(&api, user, "").await;
    let ratings = [Rating::Again, Rating::Hard, Rating::Good, Rating::Easy];
    for group in [&ids, &new_cards] {
        for (card, rating) in group.iter().zip(ratings) {
            let item = items(&today)
                .iter()
                .find(|item| card_of(item) == *card && memory_of(item) == Memory::Read)
                .unwrap();
            let shown = item["next_due"][rating.as_str()].as_str().unwrap();
            let shown = OffsetDateTime::parse(shown, &Rfc3339).unwrap();
            reviewed(&api, user, &[(*card, Memory::Read)], rating, 0).await;
            let stored: OffsetDateTime = sqlx::query_scalar(
                "SELECT due_at FROM card_memories WHERE card_id = $1 AND memory = 'read'",
            )
            .bind(card)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
            assert_eq!(shown, stored, "{rating:?}");
        }
    }
    let face = &items(&today)
        .iter()
        .find(|item| card_of(item) == ids[0])
        .unwrap()["face"];
    assert_eq!(face["meaning"]["vi"], "nghia");
    assert_eq!(face["ai_fields"], json!(["meaning_vi"]));
    assert_eq!(face["sentence"], Value::Null);
    for name in ["audio_uk_url", "audio_us_url", "image_url"] {
        assert_eq!(face[name], Value::Null);
    }
}

/// Cards that fit every game that needs no audio, reviewed long ago.
async fn playable(api: &Api, user: Uuid, count: usize) -> Vec<Uuid> {
    let ids = cards(api, user, count).await;
    for (number, id) in ids.iter().enumerate() {
        sqlx::query("UPDATE cards SET paraphrases = $2, collocations = $3 WHERE id = $1")
            .bind(id)
            .bind(json!([format!("like {number}")]))
            .bind(json!([format!("make word{number:03}")]))
            .execute(&api.db.pool)
            .await
            .unwrap();
        let sentence = format!("Here is Word{number:03}, as said.");
        let context = json!({"sentence": sentence, "source_kind": "manual"});
        let path = format!("/api/v1/cards/{id}/contexts");
        assert_eq!(post(api, user, &path, &context).await.status, 201);
    }
    learned(api, user, &ids, 30).await;
    ids
}

fn good_choices(item: &Value, correct: &str) {
    let choices = item["choices"].as_array().unwrap();
    let texts: BTreeSet<&str> = choices
        .iter()
        .map(|choice| choice["text"].as_str().unwrap())
        .collect();
    assert_eq!((choices.len(), texts.len()), (4, 4), "{item}");
    let right: Vec<&str> = choices
        .iter()
        .filter(|choice| choice["correct"] == true)
        .map(|choice| choice["text"].as_str().unwrap())
        .collect();
    assert_eq!(right, [correct], "{item}");
}

async fn headwords(api: &Api) -> BTreeMap<Uuid, String> {
    sqlx::query_as::<_, (Uuid, String)>("SELECT id, headword FROM cards")
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

async fn round(api: &Api, user: Uuid, kind: &str, body: Value) -> crate::support::Reply {
    post(api, user, &format!("/api/v1/games/{kind}/rounds"), &body).await
}

#[tokio::test]
async fn f07_r04_games_fit_the_card() {
    let api = api().await;
    at_local(&api, 12, 0, 0);
    let user = Uuid::now_v7();
    playable(&api, user, 12).await;
    let words = headwords(&api).await;

    let plain = queue(&api, user, "?games=false").await;
    assert!(items(&plain).iter().all(|item| item["game"] == "flashcard"));
    assert!(
        items(&plain)
            .iter()
            .all(|item| item["choices"] == json!([]))
    );

    let mixed = queue(&api, user, "?games=true").await;
    let mut played = BTreeSet::new();
    for item in items(&mixed) {
        let game = item["game"].as_str().unwrap().to_owned();
        let headword = &words[&card_of(item)];
        match game.as_str() {
            "flashcard" => {
                assert_eq!(item["choices"], json!([]));
                assert_eq!(item["synonyms"], json!([]));
            }
            "synonym_pairs" => {
                assert_eq!(memory_of(item), Memory::Read);
                assert_eq!(item["choices"], json!([]));
                assert_eq!(item["synonyms"].as_array().unwrap().len(), 1);
            }
            "patch_sentence" => {
                assert_eq!(memory_of(item), Memory::Read);
                good_choices(item, headword);
                assert!(item["face"]["sentence"].as_str().unwrap().contains("Word"));
                assert_eq!(item["synonyms"], json!([]));
            }
            other => panic!("{other} does not fit: there is no audio and `use` is off"),
        }
        played.insert(game);
    }
    assert_eq!(played.len(), 3, "a session is mixed: {played:?}");

    for kind in ["synonym_pairs", "patch_sentence", "collocation_match"] {
        let reply = round(&api, user, kind, json!({})).await;
        assert_eq!(reply.status, 200, "{kind}: {}", reply.text());
        let body = reply.json();
        let found = body["items"].as_array().unwrap();
        assert_eq!(found.len(), 8, "{kind}");
        let distinct: BTreeSet<Uuid> = found.iter().map(card_of).collect();
        assert_eq!(distinct.len(), 8);
        for item in found {
            let headword = &words[&card_of(item)];
            assert_eq!(item["headword"], json!(headword));
            assert_eq!(memory_of(item), Memory::Read, "`use` is off");
            match kind {
                "synonym_pairs" => {
                    assert_eq!(item["synonyms"].as_array().unwrap().len(), 1);
                    assert_eq!(item["choices"], json!([]));
                }
                "patch_sentence" => {
                    good_choices(item, headword);
                    assert!(item["sentence"].as_str().unwrap().contains("Here is"));
                }
                _ => good_choices(item, &format!("make {headword}")),
            }
        }
    }
    let four = round(&api, user, "synonym_pairs", json!({"size": 4})).await;
    assert_eq!(four.json()["items"].as_array().unwrap().len(), 4);
    for body in [
        json!({"size": 3}),
        json!({"size": 21}),
        json!({"size": "8"}),
        json!({"n": 1}),
    ] {
        assert_eq!(
            round(&api, user, "synonym_pairs", body.clone())
                .await
                .status,
            422,
            "{body}"
        );
    }
    for kind in ["flashcard", "chess"] {
        assert_eq!(
            round(&api, user, kind, json!({})).await.status,
            404,
            "{kind}"
        );
    }
    // No card has audio yet.
    for kind in ["catch_sound", "type_by_ear"] {
        let reply = round(&api, user, kind, json!({})).await;
        assert_eq!(
            (reply.status, reply.code()),
            (404, "NOT_ENOUGH_CARDS".to_owned())
        );
    }
    let stranger = round(&api, Uuid::now_v7(), "synonym_pairs", json!({})).await;
    assert_eq!(stranger.code(), "NOT_ENOUGH_CARDS");
}

#[tokio::test]
async fn f07_r04_a_round_takes_due_cards_first_and_changes_nothing() {
    let api = api().await;
    at_local(&api, 12, 0, 0);
    let user = Uuid::now_v7();
    let ids = playable(&api, user, 12).await;
    // Just reviewed: these two are not due and were reviewed last.
    let fresh: Vec<(Uuid, Memory)> = ids[..2].iter().map(|id| (*id, Memory::Read)).collect();
    reviewed(&api, user, &fresh, Rating::Good, 0).await;
    // A card that was never reviewed is left out, so a game cannot bring in new words.
    let unseen = add(&api, user, "unseen", Origin::Manual).await;
    sqlx::query("UPDATE cards SET paraphrases = '[\"x\"]' WHERE id = $1")
        .bind(unseen)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let log = api.db.count("SELECT count(*) FROM reviews").await;

    let used = key();
    let url = "/api/v1/games/synonym_pairs/rounds";
    let body = json!({"size": 10});
    let first = api.post_as(user, url, &body, Some(&used)).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let played: BTreeSet<Uuid> = first.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(card_of)
        .collect();
    assert_eq!(played, ids[2..].iter().copied().collect());
    let again = api.post_as(user, url, &body, Some(&used)).await;
    assert_eq!(again.json(), first.json());
    assert_eq!(api.db.count("SELECT count(*) FROM reviews").await, log);
    let without_key = api.post_as(user, url, &body, None).await;
    assert_eq!(without_key.status, 400, "{}", without_key.text());

    // Seven cards that fit are not a round.
    sqlx::query("UPDATE cards SET paraphrases = '[]' WHERE id = ANY($1)")
        .bind(&ids[..5])
        .execute(&api.db.pool)
        .await
        .unwrap();
    let seven = round(&api, user, "synonym_pairs", json!({"size": 4})).await;
    assert_eq!(seven.code(), "NOT_ENOUGH_CARDS", "{}", seven.text());
    let size = round(&api, user, "synonym_pairs", json!({"size": 2})).await;
    refused(&size, "size", "INVALID");

    // Fewer than 8 active cards: the queue offers no game.
    sqlx::query("UPDATE cards SET state = 'known' WHERE id = ANY($1)")
        .bind(&ids[..6])
        .execute(&api.db.pool)
        .await
        .unwrap();
    let small = queue(&api, user, "?games=true").await;
    assert!(!items(&small).is_empty());
    assert!(items(&small).iter().all(|item| item["game"] == "flashcard"));
}
