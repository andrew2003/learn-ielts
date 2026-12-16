//! The card calls (F07-R01, R05, R07, R12, F13-R01, F02-R08, F02-R18).

use learning::content::{Clip, ClipAudio, ContentError};
use learning::dictionary::Source;
use learning::practice::ActiveExam;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::cards::{
    CARDS, api, deck, delete, field, key, make, patch, path, post, read, refused, word,
};
use crate::support::dictionary::load;
use crate::support::{Api, Reply};

async fn lookup(api: &Api, word: &str) -> Value {
    let reply = api
        .get_as(
            Uuid::now_v7(),
            &format!("/api/v1/dictionary/lookup?q={word}"),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn memory<'a>(card: &'a Value, name: &str) -> &'a Value {
    card["memories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|memory| memory["memory"] == name)
        .unwrap()
}

fn sentences(card: &Value) -> Vec<String> {
    card["contexts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|context| context["sentence"].as_str().unwrap().to_owned())
        .collect()
}

fn context(sentence: &str) -> Value {
    json!({"sentence": sentence, "source_kind": "manual"})
}

#[tokio::test]
async fn f07_r01_quick_add_takes_the_most_common_meaning() {
    let api = api().await;
    let user = Uuid::now_v7();
    let found = lookup(&api, "curator").await;
    let entry = &found["entries"][0];
    let sense = &entry["senses"][0];

    let card = word(&api, user, "  Curator ").await;
    assert_eq!(card["headword"], "Curator", "as typed, never corrected");
    assert_eq!(card["pos"], entry["pos"]);
    assert_eq!(card["meaning"], sense["meaning"]);
    assert_eq!(card["ipa_uk"], entry["ipa_uk"]);
    assert_eq!(card["ipa_us"], entry["ipa_us"]);
    assert_eq!(card["word_family"], entry["word_family"]);
    assert_eq!(card["cefr"], sense["cefr"]);
    assert_eq!(card["needs_check"], false);
    assert_eq!(card["autofill"], "pending");
    assert_eq!(card["state"], "active");
    assert_eq!(card["stage"], "new");
    assert_eq!(card["revision"], 1);
    assert_eq!(card["contexts"], json!([]));
    for name in ["image_url", "audio_uk_url", "audio_us_url", "note", "topic"] {
        assert_eq!(card[name], Value::Null, "{name}");
    }
    assert_eq!(card["cambridge_checked_at"], Value::Null);
    let ipa = field(&card, "ipa_uk").unwrap();
    assert_eq!(
        ipa,
        &json!({"field": "ipa_uk", "source": "original", "revision": 0, "can_restore": false})
    );
    assert!(field(&card, "note").is_none(), "an empty field has no row");
    assert!(field(&card, "paraphrases").is_none());
    assert_eq!(memory(&card, "read")["enabled"], true);
    assert_eq!(memory(&card, "listen")["enabled"], true);
    assert_eq!(memory(&card, "use")["enabled"], false);
    assert_eq!(memory(&card, "read")["due_at"], Value::Null);
    assert_eq!(read(&api, user, &card).await, card);

    let unknown = word(&api, user, "zzyzzq").await;
    assert_eq!(unknown["needs_check"], true);
    assert_eq!(unknown["meaning"], json!({"vi": null, "en": null}));
    assert_eq!(unknown["pos"], Value::Null);
    assert_eq!(unknown["fields"], json!([]));
    assert_eq!(unknown["autofill"], "pending");
}

#[tokio::test]
async fn f07_r01_the_learner_meaning_and_the_chosen_sense_are_kept() {
    let api = api().await;
    let user = Uuid::now_v7();
    let found = lookup(&api, "record").await;
    assert_eq!(found["entries"].as_array().unwrap().len(), 2);

    // Two parts of speech: none is guessed; the other language is never added.
    let own = make(
        &api,
        user,
        json!({"headword": "record", "meaning_en": " my words "}),
    )
    .await;
    assert_eq!(own["meaning"], json!({"vi": null, "en": "my words"}));
    assert_eq!(own["pos"], Value::Null);
    assert_eq!(own["ipa_uk"], found["entries"][0]["ipa_uk"]);
    assert_eq!(field(&own, "meaning_en").unwrap()["source"], "user");
    assert_eq!(field(&own, "ipa_uk").unwrap()["source"], "original");

    let verb = &found["entries"][1];
    let asked = make(
        &api,
        user,
        json!({"headword": "record", "pos": "verb", "meaning_vi": "ghi"}),
    )
    .await;
    assert_eq!(asked["pos"], "verb");
    assert_eq!(asked["meaning"], json!({"vi": "ghi", "en": null}));
    assert_eq!(asked["ipa_uk"], verb["ipa_uk"]);
    assert_eq!(field(&asked, "pos").unwrap()["source"], "user");

    // One part of speech: it is taken.
    let single = make(
        &api,
        user,
        json!({"headword": "curator", "meaning_vi": "x"}),
    )
    .await;
    assert_eq!(single["pos"], "noun");

    let chosen = make(
        &api,
        user,
        json!({"headword": "record", "sense_id": verb["senses"][0]["sense_id"]}),
    )
    .await;
    assert_eq!(chosen["pos"], "verb");
    assert_eq!(chosen["meaning"], verb["senses"][0]["meaning"]);
    assert_eq!(chosen["ipa_us"], verb["ipa_us"]);
}

#[tokio::test]
async fn f07_r01_a_card_request_is_checked() {
    let api = api().await;
    let user = Uuid::now_v7();
    let long = "a".repeat(101);
    for (body, name, code) in [
        (json!({}), "headword", "REQUIRED"),
        (json!({"headword": "   "}), "headword", "INVALID"),
        (json!({"headword": long}), "headword", "INVALID"),
        (json!({"headword": "a\u{0}b"}), "headword", "INVALID"),
        (json!({"headword": "a\nb"}), "headword", "INVALID"),
        (json!({"headword": "a", "pos": "thing"}), "pos", "INVALID"),
        (
            json!({"headword": "a", "meaning_vi": "x".repeat(501)}),
            "meaning_vi",
            "INVALID",
        ),
        (
            json!({"headword": "a", "meaning_en": "x\u{0}"}),
            "meaning_en",
            "INVALID",
        ),
        (
            json!({"headword": "a", "sense_id": "1"}),
            "sense_id",
            "INVALID",
        ),
        (json!({"headword": "a", "deck_id": 1}), "deck_id", "INVALID"),
        (
            json!({"headword": "a", "use_memory": "yes"}),
            "use_memory",
            "INVALID",
        ),
        (
            json!({"headword": "a", "user_id": user}),
            "user_id",
            "UNKNOWN_FIELD",
        ),
        (
            json!({"headword": "a", "context": {"source_kind": "manual"}}),
            "context.sentence",
            "REQUIRED",
        ),
        (
            json!({"headword": "a", "context": context("  ")}),
            "context.sentence",
            "INVALID",
        ),
        (
            json!({"headword": "a", "context": context(&"x".repeat(501))}),
            "context.sentence",
            "INVALID",
        ),
        (
            json!({"headword": "a", "context": {"sentence": "s", "source_kind": "other"}}),
            "context.source_kind",
            "INVALID",
        ),
        (
            json!({"headword": "a", "context": {"sentence": "s", "source_kind": "manual", "start_ms": 5}}),
            "context.end_ms",
            "REQUIRED",
        ),
        (
            json!({"headword": "a", "context": {"sentence": "s", "source_kind": "manual", "start_ms": 5, "end_ms": 4}}),
            "context.end_ms",
            "INVALID",
        ),
    ] {
        let reply = post(&api, user, CARDS, &body).await;
        refused(&reply, name, code);
    }
    let without_key = api
        .post_as(user, CARDS, &json!({"headword": "a"}), None)
        .await;
    assert_eq!(without_key.status, 400, "{}", without_key.text());
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 0);
}

#[tokio::test]
async fn f07_r01_same_meaning_adds_a_context() {
    let api = api().await;
    let user = Uuid::now_v7();
    let body = |sentence: &str| json!({"headword": "curator", "context": context(sentence)});
    let first = make(&api, user, body("The curator spoke.")).await;

    let again = post(&api, user, CARDS, &body("Ask the curator.")).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json()["merged_into"], first["id"]);
    let merged = again.json()["card"].clone();
    assert_eq!(merged["id"], first["id"]);
    assert_eq!(
        sentences(&merged),
        ["The curator spoke.", "Ask the curator."]
    );
    assert_eq!(merged["revision"], 2);

    // The same sentence changes nothing.
    let same = post(&api, user, CARDS, &body("  Ask the   curator. ")).await;
    assert_eq!(same.status, 200);
    assert_eq!(same.json()["card"], merged);

    let with_use = post(
        &api,
        user,
        CARDS,
        &json!({"headword": "curator", "use_memory": true}),
    )
    .await;
    assert_eq!(memory(&with_use.json()["card"], "use")["enabled"], true);
    assert_eq!(with_use.json()["card"]["revision"], 3);

    // Two calls at once make one card.
    let receive = json!({"headword": "receive"});
    let (one, two) = tokio::join!(
        post(&api, user, CARDS, &receive),
        post(&api, user, CARDS, &receive),
    );
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 201], "{} / {}", one.text(), two.text());
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 2);

    // Another sense of the word is another card.
    let senses: Vec<Value> = lookup(&api, "study").await["entries"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|entry| entry["senses"].as_array().unwrap().clone())
        .collect();
    for sense in &senses[..2] {
        make(
            &api,
            user,
            json!({"headword": "study", "sense_id": sense["sense_id"]}),
        )
        .await;
    }
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 4);
}

#[tokio::test]
async fn f07_r01_a_card_keeps_at_most_fifty_sentences() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    let contexts = format!("{}/contexts", path(&card));
    for number in 0..50 {
        let reply = post(
            &api,
            user,
            &contexts,
            &context(&format!("Sentence {number}.")),
        )
        .await;
        assert_eq!(reply.status, 201, "{}", reply.text());
    }
    let one_more = post(&api, user, &contexts, &context("One more.")).await;
    refused(&one_more, "contexts", "TOO_MANY");
    // A known sentence is still nothing to add.
    let known = post(&api, user, &contexts, &context("Sentence 0.")).await;
    assert_eq!(known.status, 201);
    let through_create = post(
        &api,
        user,
        CARDS,
        &json!({"headword": "curator", "context": context("Yet another.")}),
    )
    .await;
    refused(&through_create, "contexts", "TOO_MANY");
    assert_eq!(api.db.count("SELECT count(*) FROM card_contexts").await, 50);
}

#[tokio::test]
async fn f07_r01_a_sentence_keeps_where_it_came_from() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    let (section, attempt) = (Uuid::now_v7(), Uuid::now_v7());
    let reply = post(
        &api,
        user,
        &format!("{}/contexts", path(&card)),
        &json!({
            "sentence": "The curator opened it.",
            "source_kind": "listening",
            "section_id": section,
            "attempt_id": attempt,
            "start_ms": 12,
            "end_ms": 12,
        }),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let saved = reply.json()["contexts"][0].clone();
    assert_eq!(saved["source_kind"], "listening");
    assert_eq!(saved["section_id"], json!(section));
    assert_eq!(saved["attempt_id"], json!(attempt));
    assert_eq!(
        (&saved["start_ms"], &saved["end_ms"]),
        (&json!(12), &json!(12))
    );
    assert_eq!(reply.json()["revision"], 2);

    let plain = post(
        &api,
        user,
        &format!("{}/contexts", path(&card)),
        &context("No audio."),
    )
    .await;
    let second = plain.json()["contexts"][1].clone();
    assert!(second.get("start_ms").is_none(), "absent, not null");
    assert_eq!(second["section_id"], Value::Null);

    let origin: String = sqlx::query_scalar("SELECT origin FROM cards")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(origin, "manual");
    make(
        &api,
        user,
        json!({"headword": "receive", "context": {"sentence": "I receive.", "source_kind": "error"}}),
    )
    .await;
    let origin: String = sqlx::query_scalar("SELECT origin FROM cards WHERE headword = 'receive'")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(origin, "error");
}

#[tokio::test]
async fn f07_r01_a_foreign_sense_or_deck_is_refused() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let record = lookup(&api, "record").await;
    let sense = &record["entries"][0]["senses"][0]["sense_id"];

    let wrong = post(
        &api,
        user,
        CARDS,
        &json!({"headword": "curator", "sense_id": sense}),
    )
    .await;
    refused(&wrong, "sense_id", "UNKNOWN_SENSE");

    for owner in [Some(other), None] {
        let id = deck(&api, owner).await;
        let reply = post(
            &api,
            user,
            CARDS,
            &json!({"headword": "curator", "deck_id": id}),
        )
        .await;
        assert_eq!(reply.status, 404, "{}", reply.text());
    }
    let unknown = post(
        &api,
        user,
        CARDS,
        &json!({"headword": "curator", "deck_id": Uuid::now_v7()}),
    )
    .await;
    assert_eq!(unknown.status, 404);
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM deck_items").await, 0);

    let own = deck(&api, Some(user)).await;
    let card = make(&api, user, json!({"headword": "curator", "deck_id": own})).await;
    // Saving it again into the list keeps one item.
    let again = post(
        &api,
        user,
        CARDS,
        &json!({"headword": "curator", "deck_id": own}),
    )
    .await;
    assert_eq!(again.status, 200);
    let items: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT deck_id, card_id, headword FROM deck_items")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(
        items,
        [(
            own,
            card["id"].as_str().unwrap().parse().unwrap(),
            "curator".to_owned()
        )]
    );
}

#[tokio::test]
async fn f07_r02_lemma_of_another_spelling_is_followed() {
    let api = api().await;
    let file = concat!(
        r#"{"word": "color", "pos": "noun", "lang_code": "en", "senses": [{"glosses": ["The look of light."]}]}"#,
        "\n",
        r#"{"word": "colour", "pos": "noun", "lang_code": "en", "senses": [{"glosses": ["British spelling of color."], "tags": ["alt-of"], "alt_of": [{"word": "color"}]}]}"#,
        "\n",
        r#"{"word": "colours", "pos": "noun", "lang_code": "en", "senses": [{"glosses": ["plural of colour"], "tags": ["form-of"], "form_of": [{"word": "colour"}]}]}"#,
        "\n",
    );
    load(
        &api.db.pool,
        Source::EnWiktionary,
        file.as_bytes(),
        api.now(),
    )
    .await
    .unwrap();

    let found = lookup(&api, "colours").await;
    assert_eq!(found["entries"].as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found["entries"][0]["headword"], "colour");
    assert_eq!(
        found["entries"][0]["senses"][0]["meaning"]["en"],
        "The look of light."
    );

    let card = word(&api, Uuid::now_v7(), "colours").await;
    assert_eq!(card["meaning"]["en"], "The look of light.");
    assert_eq!(card["needs_check"], false);
}

#[tokio::test]
async fn f07_r01_cards_are_listed_newest_first_and_filtered() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let own = deck(&api, Some(user)).await;
    let mut made = Vec::new();
    for body in [
        json!({"headword": "curator", "deck_id": own}),
        json!({"headword": "car park"}),
        json!({"headword": "zz_100%"}),
    ] {
        api.clock.advance(1);
        made.push(make(&api, user, body).await);
    }
    word(&api, other, "curator").await;

    let list = async |query: &str| {
        let reply = api.get_as(user, &format!("{CARDS}{query}")).await;
        assert_eq!(reply.status, 200, "{query}: {}", reply.text());
        reply.json()
    };
    let words = |page: &Value| -> Vec<String> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["headword"].as_str().unwrap().to_owned())
            .collect()
    };

    let all = list("").await;
    assert_eq!(words(&all), ["zz_100%", "car park", "curator"]);
    assert_eq!(
        (&all["has_more"], &all["next_cursor"]),
        (&json!(false), &Value::Null)
    );
    let summary = &all["items"][2];
    assert_eq!(summary["id"], made[0]["id"]);
    assert_eq!(summary["stage"], "new");
    assert_eq!(summary["memories"], made[0]["memories"]);
    assert!(summary.get("contexts").is_none());

    let first = list("?limit=2").await;
    assert_eq!(words(&first), ["zz_100%", "car park"]);
    assert_eq!(first["has_more"], true);
    let next = list(&format!(
        "?limit=2&cursor={}",
        first["next_cursor"].as_str().unwrap()
    ))
    .await;
    assert_eq!(words(&next), ["curator"]);
    assert_eq!(next["has_more"], false);

    assert_eq!(words(&list("?q=CAR%20PA").await), ["car park"]);
    assert_eq!(words(&list("?q=%25").await), ["zz_100%"], "no wildcard");
    assert_eq!(words(&list("?q=_").await), ["zz_100%"], "no wildcard");
    assert_eq!(words(&list(&format!("?deck_id={own}")).await), ["curator"]);
    assert_eq!(words(&list("?needs_check=true").await), ["zz_100%"]);
    assert_eq!(
        words(&list("?needs_check=false").await),
        ["car park", "curator"]
    );
    assert_eq!(words(&list("?state=known").await), Vec::<String>::new());

    post(
        &api,
        user,
        &format!("{}/state", path(&made[1])),
        &json!({"state": "known"}),
    )
    .await;
    assert_eq!(words(&list("?state=known").await), ["car park"]);
    delete(&api, user, &format!("{}?revision=2", path(&made[1]))).await;
    assert_eq!(words(&list("").await), ["zz_100%", "curator"]);

    // Another learner's list gives nothing.
    let foreign = api.get_as(other, &format!("{CARDS}?deck_id={own}")).await;
    assert_eq!(foreign.json()["items"], json!([]));

    for query in ["?cursor=%21", "?cursor=YWJj"] {
        let reply = api.get_as(user, &format!("{CARDS}{query}")).await;
        assert_eq!(reply.status, 400, "{query}");
    }
    for query in [
        "?limit=0",
        "?limit=101",
        "?state=gone",
        "?deck_id=1",
        "?needs_check=1",
        "?q=",
    ] {
        let reply = api.get_as(user, &format!("{CARDS}{query}")).await;
        assert_eq!(reply.status, 422, "{query}");
    }
}

#[tokio::test]
async fn f07_r12_state_and_checks_change_the_card_revision() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    let state = format!("{}/state", path(&card));
    let verify = format!("{}/verify-cambridge", path(&card));

    let suspended = post(&api, user, &state, &json!({"state": "suspended"}))
        .await
        .json();
    assert_eq!(
        (&suspended["state"], &suspended["revision"]),
        (&json!("suspended"), &json!(2))
    );
    let same = post(&api, user, &state, &json!({"state": "suspended"}))
        .await
        .json();
    assert_eq!(same["revision"], 2);
    let used = post(&api, user, &state, &json!({"use_memory": true}))
        .await
        .json();
    assert_eq!(memory(&used, "use")["enabled"], true);
    assert_eq!(
        (&used["state"], &used["revision"]),
        (&json!("suspended"), &json!(3))
    );
    let both = post(
        &api,
        user,
        &state,
        &json!({"state": "active", "use_memory": false}),
    )
    .await
    .json();
    assert_eq!(memory(&both, "use")["enabled"], false);
    assert_eq!(
        (&both["state"], &both["revision"]),
        (&json!("active"), &json!(4))
    );
    for body in [
        json!({}),
        json!({"state": "gone"}),
        json!({"use_memory": 1}),
    ] {
        assert_eq!(post(&api, user, &state, &body).await.status, 422, "{body}");
    }

    let checked = post(&api, user, &verify, &json!({"verified": true}))
        .await
        .json();
    assert!(checked["cambridge_checked_at"].is_string());
    assert_eq!(checked["revision"], 5);
    api.clock.advance(60);
    let again = post(&api, user, &verify, &json!({"verified": true}))
        .await
        .json();
    assert_eq!(
        again["cambridge_checked_at"],
        checked["cambridge_checked_at"]
    );
    assert_eq!(again["revision"], 5);
    let cleared = post(&api, user, &verify, &json!({"verified": false}))
        .await
        .json();
    assert_eq!(cleared["cambridge_checked_at"], Value::Null);
    assert_eq!(cleared["revision"], 6);
    assert_eq!(post(&api, user, &verify, &json!({})).await.status, 422);
}

async fn edit(api: &Api, user: Uuid, card: &Value, ops: Value) -> Reply {
    patch(api, user, &path(card), &json!({"ops": ops})).await
}

async fn edited(api: &Api, user: Uuid, card: &Value, ops: Value) -> Value {
    let reply = edit(api, user, card, ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

#[tokio::test]
async fn f13_r01_a_stale_field_conflicts_alone() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;

    let first = edited(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 0, "value": "one"}]),
    )
    .await;
    assert_eq!(first["conflicts"], json!([]));
    assert_eq!(first["card"]["note"], "one");
    assert_eq!(first["card"]["revision"], 2);
    assert_eq!(
        field(&first["card"], "note").unwrap(),
        &json!({"field": "note", "source": "user", "revision": 1, "can_restore": true})
    );

    // The other device saw revision 0 of both fields.
    let other = edited(
        &api,
        user,
        &card,
        json!([
            {"field": "note", "base_revision": 0, "value": "late"},
            {"field": "cefr", "base_revision": 0, "value": "B2"},
        ]),
    )
    .await;
    assert_eq!(
        other["conflicts"],
        json!([{"field": "note", "current_revision": 1}])
    );
    assert_eq!(other["card"]["note"], "one");
    assert_eq!(other["card"]["cefr"], "B2");
    assert_eq!(other["card"]["revision"], 3);

    // Only conflicts: nothing changes.
    let none = edited(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 9, "value": "x"}]),
    )
    .await;
    assert_eq!(none["card"]["revision"], 3);

    edited(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 1, "value": "two"}]),
    )
    .await;
    let back = edited(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 2, "restore_previous": true}]),
    )
    .await;
    assert_eq!(back["card"]["note"], "one");
    assert_eq!(field(&back["card"], "note").unwrap()["revision"], 3);
    let forth = edited(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 3, "restore_previous": true}]),
    )
    .await;
    assert_eq!(forth["card"]["note"], "two", "restore swaps");

    // The source comes back with the value.
    let ipa = card["ipa_uk"].clone();
    let typed = edited(
        &api,
        user,
        &card,
        json!([{"field": "ipa_uk", "base_revision": 0, "value": "mine"}]),
    )
    .await;
    assert_eq!(field(&typed["card"], "ipa_uk").unwrap()["source"], "user");
    let restored = edited(
        &api,
        user,
        &card,
        json!([{"field": "ipa_uk", "base_revision": 1, "restore_previous": true}]),
    )
    .await;
    assert_eq!(restored["card"]["ipa_uk"], ipa);
    assert_eq!(
        field(&restored["card"], "ipa_uk").unwrap()["source"],
        "original"
    );

    // Every kind of value, and `null` clears.
    let all = edited(
        &api,
        user,
        &card,
        json!([
            {"field": "pos", "base_revision": 0, "value": "verb"},
            {"field": "meaning_vi", "base_revision": 0, "value": "  moi "},
            {"field": "meaning_en", "base_revision": 0, "value": null},
            {"field": "word_family", "base_revision": 0, "value": ["curate", " curation "]},
            {"field": "paraphrases", "base_revision": 0, "value": ["keeper"]},
            {"field": "collocations", "base_revision": 0, "value": []},
            {"field": "topic", "base_revision": 0, "value": "arts_media"},
        ]),
    )
    .await;
    assert_eq!(all["conflicts"], json!([]));
    let now = &all["card"];
    assert_eq!(now["pos"], "verb");
    assert_eq!(now["meaning"]["vi"], "moi");
    assert_eq!(now["meaning"]["en"], Value::Null);
    assert_eq!(now["word_family"], json!(["curate", "curation"]));
    assert_eq!(now["paraphrases"], json!(["keeper"]));
    assert_eq!(now["collocations"], json!([]));
    assert_eq!(now["topic"], "arts_media");
    assert_eq!(read(&api, user, &card).await, *now);
}

#[tokio::test]
async fn f13_r01_a_bad_edit_applies_nothing() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    let good = json!({"field": "note", "base_revision": 0, "value": "kept?"});
    let many: Vec<String> = (0..31).map(|number| number.to_string()).collect();
    for bad in [
        json!({"field": "cefr", "base_revision": 0}),
        json!({"field": "cefr", "base_revision": 0, "value": "B2", "restore_previous": true}),
        json!({"field": "cefr", "base_revision": 0, "value": "B3"}),
        json!({"field": "cefr", "base_revision": 0, "value": ["B2"]}),
        json!({"field": "pos", "base_revision": 0, "value": "thing"}),
        json!({"field": "ipa_us", "base_revision": 0, "value": "i".repeat(61)}),
        json!({"field": "meaning_en", "base_revision": 0, "value": "m".repeat(501)}),
        json!({"field": "topic", "base_revision": 0, "value": "cooking"}),
        json!({"field": "word_family", "base_revision": 0, "value": "one"}),
        json!({"field": "word_family", "base_revision": 0, "value": [""]}),
        json!({"field": "word_family", "base_revision": 0, "value": ["w".repeat(201)]}),
        json!({"field": "paraphrases", "base_revision": 0, "value": many}),
        json!({"field": "paraphrases", "base_revision": 0, "value": ["a\u{0}"]}),
        json!({"field": "headword", "base_revision": 0, "value": "x"}),
        json!({"field": "cefr", "base_revision": -1, "value": "B2"}),
        json!({"field": "cefr", "value": "B2"}),
        json!({"field": "cefr", "base_revision": 0, "value": "B2", "source": "ai"}),
        json!({"field": "note", "base_revision": 0, "value": "twice"}),
    ] {
        let reply = edit(&api, user, &card, json!([good, bad])).await;
        assert_eq!(reply.status, 422, "{bad}: {}", reply.text());
    }
    let long_note = edit(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 0, "value": "n".repeat(2001)}]),
    )
    .await;
    assert_eq!(long_note.status, 422);
    let nothing = edit(
        &api,
        user,
        &card,
        json!([good, {"field": "cefr", "base_revision": 0, "restore_previous": true}]),
    )
    .await;
    refused(&nothing, "ops", "NOTHING_TO_RESTORE");
    for ops in [
        json!([]),
        json!((0..21).map(|_| good.clone()).collect::<Vec<_>>()),
    ] {
        assert_eq!(edit(&api, user, &card, ops).await.status, 422);
    }
    assert_eq!(read(&api, user, &card).await, card);
}

#[tokio::test]
async fn f13_r01_delete_and_edit_keep_the_edit() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    edited(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 0, "value": "keep"}]),
    )
    .await;

    let stale = delete(&api, user, &format!("{}?revision=1", path(&card))).await;
    assert_eq!(
        (stale.status, stale.code()),
        (409, "DELETED_BUT_EDITED".to_owned())
    );
    for query in ["", "?revision=-1", "?revision=x"] {
        let reply = delete(&api, user, &format!("{}{query}", path(&card))).await;
        assert_eq!(reply.status, 422, "{query}: {}", reply.text());
    }
    let gone = delete(&api, user, &format!("{}?revision=2", path(&card))).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    let again = delete(&api, user, &format!("{}?revision=1", path(&card))).await;
    assert_eq!(again.status, 204);

    assert_eq!(api.get_as(user, &path(&card)).await.status, 404);
    let late = edit(
        &api,
        user,
        &card,
        json!([{"field": "note", "base_revision": 1, "value": "late"}]),
    )
    .await;
    assert_eq!(
        (late.status, late.code()),
        (409, "DELETED_BUT_EDITED".to_owned())
    );
    for (call, body) in [
        ("contexts", context("Late.")),
        ("state", json!({"state": "known"})),
        ("verify-cambridge", json!({"verified": true})),
        ("autofill", json!({})),
    ] {
        let reply = post(&api, user, &format!("{}/{call}", path(&card)), &body).await;
        assert_eq!(reply.status, 404, "{call}: {}", reply.text());
    }
    assert_eq!(
        api.get_as(user, &format!("{}/clips", path(&card)))
            .await
            .status,
        404
    );

    let restore = format!("{}/restore", path(&card));
    let back = post(&api, user, &restore, &json!({})).await;
    assert_eq!(back.status, 200, "{}", back.text());
    assert_eq!(back.json()["note"], "keep");
    let unchanged = post(&api, user, &restore, &json!({})).await;
    assert_eq!(unchanged.json(), back.json());

    let revision = back.json()["revision"].as_i64().unwrap();
    delete(&api, user, &format!("{}?revision={revision}", path(&card))).await;
    let newer = word(&api, user, "curator").await;
    assert_ne!(newer["id"], card["id"]);
    let duplicate = post(&api, user, &restore, &json!({})).await;
    refused(&duplicate, "card_id", "DUPLICATE");
}

#[tokio::test]
async fn f07_r01_a_repeated_key_answers_the_same_and_the_revision_is_part_of_a_delete() {
    let api = api().await;
    let user = Uuid::now_v7();
    let body = json!({"headword": "curator"});
    let used = key();
    let first = api.post_as(user, CARDS, &body, Some(&used)).await;
    let second = api.post_as(user, CARDS, &body, Some(&used)).await;
    assert_eq!((second.status, second.json()), (201, first.json()));
    assert_eq!(
        second.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    let changed = api
        .post_as(user, CARDS, &json!({"headword": "cat"}), Some(&used))
        .await;
    assert_eq!(changed.code(), "IDEMPOTENCY_MISMATCH");

    let card = first.json();
    let used = key();
    let stale = format!("{}?revision=0", path(&card));
    let current = format!("{}?revision=1", path(&card));
    assert_eq!(api.delete_as(user, &stale, Some(&used)).await.status, 409);
    assert_eq!(api.delete_as(user, &current, Some(&used)).await.status, 204);
    assert_eq!(api.delete_as(user, &current, Some(&used)).await.status, 204);
}

/// Every call on a card that carries word meanings, as `(method, path, body)`.
fn locked_calls(card: &str) -> Vec<(&'static str, String, Value)> {
    vec![
        ("GET", CARDS.to_owned(), Value::Null),
        ("POST", CARDS.to_owned(), json!({"headword": "cat"})),
        ("GET", card.to_owned(), Value::Null),
        (
            "PATCH",
            card.to_owned(),
            json!({"ops": [{"field": "note", "base_revision": 0, "value": "x"}]}),
        ),
        ("POST", format!("{card}/restore"), json!({})),
        ("POST", format!("{card}/contexts"), context("During.")),
        ("POST", format!("{card}/state"), json!({"state": "known"})),
        (
            "POST",
            format!("{card}/verify-cambridge"),
            json!({"verified": true}),
        ),
        ("GET", format!("{card}/clips"), Value::Null),
        ("GET", "/api/v1/reviews/queue".to_owned(), Value::Null),
        (
            "POST",
            "/api/v1/games/synonym_pairs/rounds".to_owned(),
            json!({}),
        ),
    ]
}

async fn call(api: &Api, user: Uuid, (method, path, body): &(&str, String, Value)) -> Reply {
    match *method {
        "GET" => api.get_as(user, path).await,
        "PATCH" => patch(api, user, path, body).await,
        _ => post(api, user, path, body).await,
    }
}

#[tokio::test]
async fn f02_r08_cards_queue_and_rounds_close_in_an_exam() {
    let api = api().await;
    let user = Uuid::now_v7();
    let create_key = key();
    let body = json!({"headword": "curator"});
    let card = api
        .post_as(user, CARDS, &body, Some(&create_key))
        .await
        .json();
    let edit_key = key();
    let ops = json!({"ops": [{"field": "note", "base_revision": 0, "value": "n"}]});
    let saved = api
        .patch_as(user, &path(&card), &ops, Some(&edit_key))
        .await;
    assert_eq!(saved.status, 200);

    api.practice.open_exam(&[Uuid::now_v7()]);
    api.clock.advance(6);
    for locked in locked_calls(&path(&card)) {
        let reply = call(&api, user, &locked).await;
        assert_eq!(
            (reply.status, reply.code()),
            (409, "EXAM_IN_PROGRESS".to_owned()),
            "{} {}",
            locked.0,
            locked.1
        );
        assert!(!reply.text().contains("curator"), "{}", locked.1);
    }
    // A stored answer is not replayed during an exam either.
    let replay = api.post_as(user, CARDS, &body, Some(&create_key)).await;
    assert_eq!(replay.code(), "EXAM_IN_PROGRESS", "{}", replay.text());
    let replay = api
        .patch_as(user, &path(&card), &ops, Some(&edit_key))
        .await;
    assert_eq!(replay.code(), "EXAM_IN_PROGRESS");

    // What shows no meaning still works.
    let autofill = post(&api, user, &format!("{}/autofill", path(&card)), &json!({})).await;
    assert_eq!(autofill.status, 202, "{}", autofill.text());
    let preview = post(
        &api,
        user,
        &format!("{CARDS}/imports"),
        &json!({"kind": "paste", "text": "cat"}),
    )
    .await;
    assert_eq!(preview.status, 201, "{}", preview.text());
    let gone = delete(&api, user, &format!("{}?revision=2", path(&card))).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
}

#[tokio::test]
async fn f07_r01_other_learners_get_404() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let card = word(&api, user, "curator").await;
    let preview = post(
        &api,
        user,
        &format!("{CARDS}/imports"),
        &json!({"kind": "paste", "text": "cat"}),
    )
    .await;
    assert_eq!(preview.status, 201, "{}", preview.text());
    let import = preview.json()["import_id"].as_str().unwrap().to_owned();
    api.content.answer_clips(Ok(vec![]));

    let at = path(&card);
    for (method, url, body) in [
        ("GET", at.clone(), Value::Null),
        (
            "PATCH",
            at.clone(),
            json!({"ops": [{"field": "note", "base_revision": 0, "value": "x"}]}),
        ),
        ("POST", format!("{at}/restore"), json!({})),
        ("POST", format!("{at}/contexts"), context("Mine now.")),
        ("POST", format!("{at}/state"), json!({"state": "known"})),
        (
            "POST",
            format!("{at}/verify-cambridge"),
            json!({"verified": true}),
        ),
        ("POST", format!("{at}/autofill"), json!({})),
        ("GET", format!("{at}/clips"), Value::Null),
        (
            "POST",
            format!("{CARDS}/imports/{import}/commit"),
            json!({}),
        ),
    ] {
        let reply = call(&api, other, &(method, url.clone(), body)).await;
        assert_eq!(reply.status, 404, "{method} {url}: {}", reply.text());
    }
    assert_eq!(
        delete(&api, other, &format!("{at}?revision=1"))
            .await
            .status,
        404
    );
    // Nothing of the owner changed, and nothing was asked for the other learner.
    assert_eq!(read(&api, user, &card).await, card);
    assert_eq!(api.content.clip_asks(), []);
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 1);
    for bad in ["not-an-id".to_owned(), Uuid::now_v7().to_string()] {
        assert_eq!(
            api.get_as(user, &format!("{CARDS}/{bad}")).await.status,
            404
        );
    }
}

fn clip(text: &str) -> Clip {
    Clip {
        section_id: Uuid::now_v7(),
        version_id: Uuid::now_v7(),
        sentence_id: Uuid::now_v7(),
        test_title: "Museum visit".to_owned(),
        text: text.to_owned(),
        accent: Some("british".to_owned()),
        audio: ClipAudio {
            url: "https://media.example.test/a.mp3?sig=x".to_owned(),
            expires_at: "2026-12-16T01:10:00Z".to_owned(),
        },
        start_ms: 100,
        end_ms: 900,
    }
}

#[tokio::test]
async fn f07_r05_clips_come_from_content() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    let clips = format!("{}/clips", path(&card));
    let given = clip("The curator spoke.");
    api.content.answer_clips(Ok(vec![given.clone()]));

    let reply = api.get_as(user, &clips).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "items": [{
                "section_id": given.section_id,
                "version_id": given.version_id,
                "sentence_id": given.sentence_id,
                "test_title": "Museum visit",
                "text": "The curator spoke.",
                "accent": "british",
                "audio_url": "https://media.example.test/a.mp3?sig=x",
                "expires_at": "2026-12-16T01:10:00Z",
                "start_ms": 100,
                "end_ms": 900,
            }],
            "youglish_allowed": true,
        })
    );
    assert_eq!(api.content.clip_asks(), [(user, "curator".to_owned(), 20)]);

    // A front the search would refuse is not sent to it.
    for headword in [
        "a".repeat(61),
        "one two three four five six".to_owned(),
        "1984".to_owned(),
    ] {
        let card = word(&api, user, &headword).await;
        let reply = api.get_as(user, &format!("{}/clips", path(&card))).await;
        assert_eq!(reply.status, 200, "{headword}");
        assert_eq!(reply.json()["items"], json!([]));
    }
    assert_eq!(api.content.clip_asks().len(), 1);

    api.content.answer_clips(Err(ContentError::Unavailable));
    let down = api.get_as(user, &clips).await;
    assert_eq!(down.status, 503, "{}", down.text());
    assert_eq!(down.header("retry-after").as_deref(), Some("5"));
}

#[tokio::test]
async fn f07_r05_youglish_follows_the_setting() {
    let api = Api::without_youglish().await;
    api.practice.answer(Ok(ActiveExam::default()));
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    api.content.answer_clips(Ok(vec![]));
    let reply = api.get_as(user, &format!("{}/clips", path(&card))).await;
    assert_eq!(
        reply.json(),
        json!({"items": [], "youglish_allowed": false})
    );
}
