//! Word lists: the learner's own and the ones built from the dictionary (F07-R01, R14, R17).

use std::collections::BTreeSet;

use learning::dictionary::Source;
use learning::system_decks;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{CARDS, api, deck, delete, errors, make, patch, post, refused, word};
use crate::support::collocations::{add, verb_noun};
use crate::support::dictionary::load;

const DECKS: &str = "/api/v1/decks";

fn path(deck: &Value) -> String {
    format!("{DECKS}/{}", deck["id"].as_str().unwrap())
}

fn id_of(value: &Value) -> Uuid {
    value["id"].as_str().unwrap().parse().unwrap()
}

async fn new_deck(api: &Api, user: Uuid, title: &str) -> Value {
    let reply = post(api, user, DECKS, &json!({"title": title})).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

async fn get(api: &Api, user: Uuid, path: &str) -> Value {
    let reply = api.get_as(user, path).await;
    assert_eq!(reply.status, 200, "{path}: {}", reply.text());
    reply.json()
}

async fn detail(api: &Api, user: Uuid, deck: &Value) -> Value {
    get(api, user, &format!("{}?limit=100", path(deck))).await
}

fn items(detail: &Value) -> &[Value] {
    detail["items"].as_array().unwrap()
}

fn item_of<'a>(detail: &'a Value, headword: &str) -> &'a Value {
    items(detail)
        .iter()
        .find(|item| item["headword"] == headword)
        .unwrap()
}

async fn add_words(api: &Api, user: Uuid, deck: &Value, cards: &[&Value]) -> Value {
    let ids: Vec<&Value> = cards.iter().map(|card| &card["id"]).collect();
    let reply = patch(api, user, &path(deck), &json!({"add_card_ids": ids})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

async fn study(api: &Api, user: Uuid, deck: &Value, body: Value) -> Value {
    let reply = post(api, user, &format!("{}/add", path(deck)), &body).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

async fn live_cards(api: &Api, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM cards WHERE user_id = $1 AND deleted_at IS NULL")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

fn counts(deck: &Value) -> (i64, i64) {
    (
        deck["word_count"].as_i64().unwrap(),
        deck["in_my_cards_count"].as_i64().unwrap(),
    )
}

#[tokio::test]
async fn f07_r14_a_deck_is_private_and_the_owners() {
    let api = api().await;
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();

    let mine = new_deck(&api, user, "  Museum words ").await;
    assert_eq!(mine["title"], "Museum words");
    assert_eq!(mine["kind"], "user");
    assert_eq!(mine["visibility"], "private");
    assert_eq!(counts(&mine), (0, 0));
    let shared = post(
        &api,
        user,
        DECKS,
        &json!({"title": "Shared", "visibility": "contribute"}),
    )
    .await;
    assert_eq!(shared.json()["visibility"], "contribute");

    for (body, field) in [
        (json!({"title": "   "}), "title"),
        (json!({"title": "x".repeat(101)}), "title"),
        (json!({}), "title"),
        (json!({"title": "a", "visibility": "public"}), "visibility"),
        (json!({"title": "a", "user_id": other}), "user_id"),
    ] {
        let reply = post(&api, user, DECKS, &body).await;
        assert_eq!(errors(&reply)[0].0, field, "{body}");
    }

    let theirs = word(&api, other, "curator").await;
    let card = word(&api, user, "record").await;
    let reply = patch(
        &api,
        user,
        &path(&mine),
        &json!({"add_card_ids": [card["id"], theirs["id"]]}),
    )
    .await;
    refused(&reply, "add_card_ids", "UNKNOWN_CARD");
    assert_eq!(counts(&detail(&api, user, &mine).await["deck"]), (0, 0));

    // Another learner cannot tell the list exists.
    assert_eq!(api.get_as(other, &path(&mine)).await.status, 404);
    let rename = json!({"title": "Taken"});
    assert_eq!(patch(&api, other, &path(&mine), &rename).await.status, 404);
    assert_eq!(delete(&api, other, &path(&mine)).await.status, 404);
    let add = format!("{}/add", path(&mine));
    assert_eq!(post(&api, other, &add, &json!({})).await.status, 404);

    let system = json!({"id": deck(&api, None).await});
    for reply in [
        patch(&api, user, &path(&system), &rename).await,
        delete(&api, user, &path(&system)).await,
    ] {
        assert_eq!((reply.status, reply.code().as_str()), (409, "SYSTEM_DECK"));
    }

    // Own lists first, then the system's, each by title; one page at a time.
    let mut seen = Vec::new();
    let mut cursor = String::new();
    loop {
        let page = get(&api, user, &format!("{DECKS}?limit=1{cursor}")).await;
        for deck in items(&page) {
            seen.push(deck["title"].as_str().unwrap().to_owned());
        }
        match page["next_cursor"].as_str() {
            Some(next) => cursor = format!("&cursor={next}"),
            None => break,
        }
    }
    assert_eq!(seen, ["Museum words", "Shared", "List"]);
    let others = get(&api, other, DECKS).await;
    assert_eq!(items(&others).len(), 1);
    assert_eq!(others["has_more"], false);
    for query in ["?limit=0", "?limit=101"] {
        assert_eq!(
            api.get_as(user, &format!("{DECKS}{query}")).await.status,
            422
        );
    }
    // `[false, "\u0000", nil uuid]`: well formed, but no title can hold a NUL.
    let nul_title = "W2ZhbHNlLCJcdTAwMDAiLCIwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMDAiXQ";
    for cursor in ["x", nul_title] {
        let reply = api.get_as(user, &format!("{DECKS}?cursor={cursor}")).await;
        assert_eq!(reply.status, 400, "{cursor}: {}", reply.text());
    }

    let changed = patch(
        &api,
        user,
        &path(&mine),
        &json!({"title": "Gallery words", "visibility": "contribute"}),
    )
    .await
    .json();
    assert_eq!(changed["title"], "Gallery words");
    assert_eq!(changed["visibility"], "contribute");
    assert_eq!(
        patch(&api, user, &path(&mine), &json!({})).await.status,
        422
    );

    add_words(&api, user, &mine, &[&card]).await;
    assert_eq!(delete(&api, user, &path(&mine)).await.status, 204);
    assert_eq!(api.get_as(user, &path(&mine)).await.status, 404);
    assert_eq!(delete(&api, user, &path(&mine)).await.status, 404);
    assert_eq!(live_cards(&api, user).await, 1, "the cards stay");

    for number in 0..199 {
        new_deck(&api, user, &format!("List {number}")).await;
    }
    let full = post(&api, user, DECKS, &json!({"title": "One more"})).await;
    refused(&full, "title", "DECK_LIMIT");
}

#[tokio::test]
async fn f07_r14_a_collocation_is_not_a_word_of_a_deck() {
    let api = api().await;
    let user = Uuid::now_v7();
    let mine = new_deck(&api, user, "Museum words").await;
    let card = word(&api, user, "curator").await;
    let phrase = add(&api, user, verb_noun("make progress")).await;

    for ids in [json!([phrase["id"]]), json!([card["id"], phrase["id"]])] {
        let reply = patch(&api, user, &path(&mine), &json!({"add_card_ids": ids})).await;
        refused(&reply, "add_card_ids", "UNKNOWN_CARD");
    }
    let found = detail(&api, user, &mine).await;
    assert_eq!(items(&found), &[] as &[Value]);
    assert_eq!(counts(&found["deck"]), (0, 0));
}

#[tokio::test]
async fn f07_r01_add_a_whole_deck_or_single_words() {
    let api = api().await;
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    let mine = new_deck(&api, user, "Museum words").await;
    let curator = word(&api, user, "curator").await;
    let record = word(&api, user, "record").await;
    let cat = word(&api, user, "cat").await;
    let added = add_words(&api, user, &mine, &[&curator, &record]).await;
    assert_eq!(counts(&added), (2, 2));
    let added = add_words(&api, user, &mine, &[&record, &cat, &cat]).await;
    assert_eq!(counts(&added), (3, 3), "a word already there is skipped");

    // One card is deleted: the list still has its word, and it can be made again.
    let card_path = format!("{CARDS}/{}?revision=1", cat["id"].as_str().unwrap());
    assert_eq!(delete(&api, user, &card_path).await.status, 204);
    let now = detail(&api, user, &mine).await;
    assert_eq!(counts(&now["deck"]), (3, 2));
    assert_eq!(item_of(&now, "cat")["card_id"], Value::Null);
    assert_eq!(item_of(&now, "curator")["card_id"], curator["id"]);
    assert_eq!(
        items(&now)
            .iter()
            .map(|item| item["headword"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["curator", "record", "cat"],
        "in the order they were put"
    );

    sqlx::query("DELETE FROM card_autofill")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let chosen = json!({"item_ids": [item_of(&now, "cat")["item_id"]]});
    assert_eq!(
        study(&api, user, &mine, chosen.clone()).await,
        json!({"added": 1, "already_had": 0})
    );
    assert_eq!(
        study(&api, user, &mine, chosen).await,
        json!({"added": 0, "already_had": 1})
    );
    assert_eq!(
        study(&api, user, &mine, json!({})).await,
        json!({"added": 0, "already_had": 3})
    );
    let again = detail(&api, user, &mine).await;
    let card_id = item_of(&again, "cat")["card_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let card = get(&api, user, &format!("{CARDS}/{card_id}")).await;
    assert_eq!(card["meaning"], cat["meaning"]);
    assert_eq!(card["autofill"], "idle");
    assert!(
        card["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|field| field["source"] == "user"),
        "{card}"
    );
    let memories = card["memories"].as_array().unwrap();
    assert_eq!(memories[2]["memory"], "use");
    assert_eq!(memories[2]["enabled"], false);
    let filtered = get(
        &api,
        user,
        &format!("{CARDS}?deck_id={}", mine["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(items(&filtered).len(), 3);
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM card_autofill")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(waiting, 0, "no fill job");

    let add = format!("{}/add", path(&mine));
    let stranger = json!({"item_ids": [item_of(&again, "cat")["item_id"], Uuid::now_v7()]});
    refused(
        &post(&api, user, &add, &stranger).await,
        "item_ids",
        "UNKNOWN_ITEM",
    );
    assert_eq!(
        post(&api, user, &add, &json!({"item_ids": []}))
            .await
            .status,
        422
    );

    // Removing touches only items of this list.
    let second = new_deck(&api, user, "Second").await;
    add_words(&api, user, &second, &[&curator]).await;
    let foreign = items(&detail(&api, user, &second).await)[0]["item_id"].clone();
    let body = json!({"remove_item_ids": [item_of(&again, "record")["item_id"], foreign]});
    assert_eq!(patch(&api, user, &path(&mine), &body).await.status, 200);
    assert_eq!(counts(&detail(&api, user, &mine).await["deck"]), (2, 2));
    assert_eq!(counts(&detail(&api, user, &second).await["deck"]), (1, 1));
    assert_eq!(live_cards(&api, user).await, 3);

    // A system list, twice at the same moment.
    system_decks::build(&api.db.pool, api.now()).await.unwrap();
    let list = system_list(&api, other, "CEFR B1 (01)").await;
    let add = format!("{}/add", path(&list));
    let whole = json!({});
    let (one, two) = tokio::join!(
        post(&api, other, &add, &whole),
        post(&api, other, &add, &whole)
    );
    assert_eq!((one.status, two.status), (200, 200), "{}", two.text());
    let sum = |name: &str| one.json()[name].as_i64().unwrap() + two.json()[name].as_i64().unwrap();
    assert_eq!((sum("added"), sum("already_had")), (2, 2));
    assert_eq!(live_cards(&api, other).await, 2);
    let shown = detail(&api, other, &list).await;
    assert_eq!(counts(&shown["deck"]), (2, 2));
    let card_id = items(&shown)[0]["card_id"].as_str().unwrap();
    let card = get(&api, other, &format!("{CARDS}/{card_id}")).await;
    assert_eq!(card["cefr"], "B1");
    assert!(
        card["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|field| field["source"] == "original"),
        "{card}"
    );

    // Reading a list shows meanings; adding only counts.
    api.practice.open_exam(&[Uuid::now_v7()]);
    api.clock.advance(600);
    let locked = api.get_as(other, &path(&list)).await;
    assert_eq!(
        (locked.status, locked.code().as_str()),
        (409, "EXAM_IN_PROGRESS")
    );
    assert_eq!(study(&api, other, &list, json!({})).await["already_had"], 2);
}

#[tokio::test]
async fn f07_r14_a_deck_holds_at_most_2000_words() {
    let api = api().await;
    let user = Uuid::now_v7();
    let mine = new_deck(&api, user, "Big").await;
    sqlx::query(
        "INSERT INTO deck_items (id, deck_id, user_id, position, headword, headword_key, \
         meaning_key) SELECT gen_random_uuid(), $1, $2, n, 'w' || n, 'w' || n, 'm' \
         FROM generate_series(1, 1999) AS n",
    )
    .bind(id_of(&mine))
    .bind(user)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let curator = word(&api, user, "curator").await;
    let record = word(&api, user, "record").await;

    let both = json!({"add_card_ids": [curator["id"], record["id"]], "title": "Renamed"});
    refused(
        &patch(&api, user, &path(&mine), &both).await,
        "add_card_ids",
        "DECK_FULL",
    );
    let unchanged = get(&api, user, &format!("{}?limit=1", path(&mine))).await;
    assert_eq!(counts(&unchanged["deck"]), (1999, 0));
    assert_eq!(unchanged["deck"]["title"], "Big");
    assert_eq!(unchanged["has_more"], true);
    let next = unchanged["next_cursor"].as_str().unwrap();
    let second = get(
        &api,
        user,
        &format!("{}?limit=1&cursor={next}", path(&mine)),
    )
    .await;
    assert_eq!(second["items"][0]["headword"], "w2");

    assert_eq!(
        counts(&add_words(&api, user, &mine, &[&curator]).await),
        (2000, 1)
    );
    let too_many = json!({"add_card_ids": vec![Uuid::now_v7(); 1001]});
    refused(
        &patch(&api, user, &path(&mine), &too_many).await,
        "add_card_ids",
        "TOO_MANY",
    );
}

async fn system_list(api: &Api, user: Uuid, title: &str) -> Value {
    let page = get(api, user, &format!("{DECKS}?limit=100")).await;
    items(&page)
        .iter()
        .find(|deck| deck["title"] == title && deck["kind"] == "system")
        .unwrap_or_else(|| panic!("no {title}: {page}"))
        .clone()
}

async fn system_titles(api: &Api, user: Uuid) -> Vec<(String, Uuid, i64)> {
    let page = get(api, user, &format!("{DECKS}?limit=100")).await;
    items(&page)
        .iter()
        .map(|deck| {
            (
                deck["title"].as_str().unwrap().to_owned(),
                id_of(deck),
                counts(deck).0,
            )
        })
        .collect()
}

async fn item_ids(api: &Api) -> BTreeSet<Uuid> {
    sqlx::query_scalar("SELECT id FROM deck_items WHERE user_id IS NULL")
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

/// A CEFR list and Vietnamese meanings for `count` made-up words of level B2.
async fn made_up_words(api: &Api, count: usize) {
    let word = |number: usize| format!("zword{number:03}");
    let mut levels = "headword,pos,CEFR,notes\ncurator,noun,C1,\n".to_owned();
    for number in 0..count {
        levels.push_str(&format!("{},noun,B2,\n", word(number)));
    }
    load(&api.db.pool, Source::Octanove, levels.as_bytes(), api.now())
        .await
        .unwrap();
    let mut meanings = String::from(
        "{\"word\": \"curator\", \"pos\": \"noun\", \"lang_code\": \"en\", \
         \"senses\": [{\"glosses\": [\"Chuyên viên.\"]}]}\n",
    );
    for number in 0..count {
        meanings.push_str(&format!(
            "{}\n",
            json!({"word": word(number), "pos": "noun", "lang_code": "en",
                   "senses": [{"glosses": [format!("nghĩa {number}")]}]})
        ));
    }
    load(
        &api.db.pool,
        Source::ViWiktionary,
        meanings.as_bytes(),
        api.now(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn f07_r17_system_decks_are_built_from_the_dictionary() {
    let api = api().await;
    let user = Uuid::now_v7();

    let built = system_decks::build(&api.db.pool, api.now()).await.unwrap();
    assert_eq!((built.lists, built.words), (4, 6));
    let first = system_titles(&api, user).await;
    let titles: Vec<(&str, i64)> = first
        .iter()
        .map(|(title, _, words)| (title.as_str(), *words))
        .collect();
    assert_eq!(
        titles,
        [
            ("CEFR A1 (01)", 2),
            ("CEFR A2 (01)", 1),
            ("CEFR B1 (01)", 2),
            ("CEFR C1 (01)", 1)
        ]
    );
    let b1 = detail(&api, user, &system_list(&api, user, "CEFR B1 (01)").await).await;
    let words: Vec<&str> = items(&b1)
        .iter()
        .map(|item| item["headword"].as_str().unwrap())
        .collect();
    assert_eq!(words, ["analyze", "record"], "one spelling of a word");
    assert!(
        items(&b1)
            .iter()
            .all(|item| item["meaning"]["vi"].is_string())
    );

    let ids = item_ids(&api).await;
    let listed: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT headword FROM deck_items WHERE user_id IS NULL ORDER BY headword",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(listed, ["analyze", "cat", "curator", "record", "study"]);
    api.clock.advance(60);
    system_decks::build(&api.db.pool, api.now()).await.unwrap();
    assert_eq!(system_titles(&api, user).await, first, "updated in place");
    assert_eq!(item_ids(&api).await, ids);

    // A quick-added card has the same meaning as the one of the list.
    make(&api, user, json!({"headword": "curator"})).await;
    let c1 = system_list(&api, user, "CEFR C1 (01)").await;
    assert_eq!(counts(&c1), (1, 1));
    assert_eq!(
        study(&api, user, &c1, json!({})).await,
        json!({"added": 0, "already_had": 1})
    );

    // A level without a single Vietnamese meaning makes no list.
    load(
        &api.db.pool,
        Source::CefrJ,
        b"headword,pos,CEFR\nzzunmeant,noun,B2\n",
        api.now(),
    )
    .await
    .unwrap();
    system_decks::build(&api.db.pool, api.now()).await.unwrap();
    assert!(
        system_titles(&api, user)
            .await
            .iter()
            .all(|(title, ..)| !title.contains("B2"))
    );

    made_up_words(&api, 150).await;
    system_decks::build(&api.db.pool, api.now()).await.unwrap();
    let large: Vec<(String, i64)> = system_titles(&api, user)
        .await
        .into_iter()
        .filter(|(title, ..)| title.contains("B2"))
        .map(|(title, _, words)| (title, words))
        .collect();
    assert_eq!(
        large,
        [
            ("CEFR B2 (01)".to_owned(), 100),
            ("CEFR B2 (02)".to_owned(), 50)
        ]
    );
    let second = system_list(&api, user, "CEFR B2 (02)").await;

    made_up_words(&api, 30).await;
    system_decks::build(&api.db.pool, api.now()).await.unwrap();
    assert_eq!(counts(&system_list(&api, user, "CEFR B2 (01)").await).0, 30);
    assert_eq!(api.get_as(user, &path(&second)).await.status, 404);
}
