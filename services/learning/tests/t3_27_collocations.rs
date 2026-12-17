//! The learner's own collocations: saving, reading, editing and counting them (F07-R20, R21, R29).

use common::db::{Service, lint};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{CARDS, api, delete, errors, patch, post, refused, word};
use crate::support::collocations::{
    COLLOCATIONS, add, answer, answer_body, items, learn, send, start, verb_noun,
};

const PROGRESS: &str = "/api/v1/progress/collocations";

fn path(collocation: &Value) -> String {
    format!("{COLLOCATIONS}/{}", collocation["id"].as_str().unwrap())
}

async fn get(api: &Api, user: Uuid, path: &str) -> Value {
    let reply = api.get_as(user, path).await;
    assert_eq!(reply.status, 200, "{path}: {}", reply.text());
    reply.json()
}

fn phrases(page: &Value) -> Vec<&str> {
    items(page)
        .iter()
        .map(|item| item["phrase"].as_str().unwrap())
        .collect()
}

fn memories(collocation: &Value) -> Vec<(&str, bool)> {
    collocation["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|memory| {
            (
                memory["memory"].as_str().unwrap(),
                memory["enabled"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn f07_r20_one_card_per_phrase() {
    let api = api().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    let body = json!({
        "phrase": "make progress",
        "pattern": "verb_noun",
        "meaning_vi": "tiến lên",
        "meaning_en": "to improve",
        "example": "We made good progress.",
        "source_kind": "listening",
        "section_id": section,
        "topic": "education",
        "register": "neutral",
        "l1_match": "different",
        "wrong_pairing": "do progress",
        "variants": ["make headway"],
    });
    let made = add(&api, user, body).await;
    assert_eq!(made["phrase"], "make progress");
    assert_eq!(made["pattern"], "verb_noun");
    assert_eq!(
        made["meaning"],
        json!({"vi": "tiến lên", "en": "to improve"})
    );
    assert_eq!(made["l1_match"], "different");
    assert_eq!(made["register"], "neutral");
    assert_eq!(made["topic"], "education");
    assert_eq!(made["wrong_pairing"], "do progress");
    assert_eq!(made["variants"], json!(["make headway"]));
    assert_eq!(made["note"], Value::Null);
    assert_eq!(made["state"], "active");
    assert_eq!(made["stage"], "new");
    assert_eq!(made["step"], "notice");
    assert_eq!(made["source"], "lesson");
    assert_eq!(made["fields"], json!([]));
    assert_eq!(
        memories(&made),
        [("read", true), ("listen", false), ("use", true)]
    );
    assert_eq!(made["contexts"][0]["sentence"], "We made good progress.");
    assert_eq!(made["contexts"][0]["source_kind"], "listening");
    assert_eq!(made["contexts"][0]["section_id"], json!(section));

    for example in ["She is making progress.", "She is making progress."] {
        let again = json!({"phrase": "  Make   Progress ", "pattern": "verb_noun",
                           "meaning_vi": "khác", "example": example});
        let merged = post(&api, user, COLLOCATIONS, &again).await;
        assert_eq!(merged.status, 200, "{}", merged.text());
        let merged = merged.json();
        assert_eq!(merged["merged_into"], made["id"]);
        assert_eq!(merged["collocation"]["meaning"]["vi"], "tiến lên");
        assert_eq!(
            merged["collocation"]["contexts"].as_array().unwrap().len(),
            2
        );
    }

    // A word card with the same headword is another card.
    let card = word(&api, user, "make progress").await;
    assert_ne!(card["id"], made["id"]);
    let cards = get(&api, user, CARDS).await;
    assert_eq!(items(&cards).len(), 1);
    assert_eq!(cards["items"][0]["id"], card["id"]);
    assert_eq!(
        phrases(&get(&api, user, COLLOCATIONS).await),
        ["make progress"]
    );
    let word_as_phrase = format!("{COLLOCATIONS}/{}", card["id"].as_str().unwrap());
    assert_eq!(api.get_as(user, &word_as_phrase).await.status, 404);

    let as_card = format!("{CARDS}/{}", made["id"].as_str().unwrap());
    let note = json!({"ops": [{"field": "note", "base_revision": 0, "value": "x"}]});
    let sentence = json!({"sentence": "Hi.", "source_kind": "manual"});
    for reply in [
        api.get_as(user, &as_card).await,
        api.get_as(user, &format!("{as_card}/clips")).await,
        patch(&api, user, &as_card, &note).await,
        delete(&api, user, &format!("{as_card}?revision=1")).await,
        post(&api, user, &format!("{as_card}/restore"), &json!({})).await,
        post(&api, user, &format!("{as_card}/contexts"), &sentence).await,
        post(
            &api,
            user,
            &format!("{as_card}/state"),
            &json!({"state": "known"}),
        )
        .await,
        post(
            &api,
            user,
            &format!("{as_card}/verify-cambridge"),
            &json!({"verified": true}),
        )
        .await,
        post(&api, user, &format!("{as_card}/autofill"), &json!({})).await,
    ] {
        assert_eq!(reply.status, 404, "{}", reply.text());
    }
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM card_autofill WHERE card_id = $1")
        .bind(made["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(jobs, 0);
}

#[tokio::test]
async fn f07_r21_a_collocation_is_checked_field_by_field() {
    let api = api().await;
    let user = Uuid::now_v7();
    let good = verb_noun("make progress");
    let with = |name: &str, value: Value| {
        let mut body = good.clone();
        body[name] = value;
        body
    };
    let long = "a".repeat(501);
    for (body, field) in [
        (with("phrase", json!("progress")), "phrase"),
        (with("phrase", json!("a b c d e f g")), "phrase"),
        (
            with("phrase", json!(format!("make {}", "x".repeat(96)))),
            "phrase",
        ),
        (with("phrase", json!("the a")), "phrase"),
        (with("pattern", json!("verb_verb")), "pattern"),
        (with("meaning_vi", json!("  ")), "meaning_vi"),
        (with("meaning_vi", json!(long)), "meaning_vi"),
        (with("meaning_en", json!(long)), "meaning_en"),
        (with("example", json!(long)), "example"),
        (with("source_kind", json!("deck")), "source_kind"),
        (with("section_id", json!("x")), "section_id"),
        (with("topic", json!("nothing")), "topic"),
        (with("register", json!("rude")), "register"),
        (with("l1_match", json!("maybe")), "l1_match"),
        (
            with("wrong_pairing", json!("x".repeat(101))),
            "wrong_pairing",
        ),
        (
            with("variants", json!(["a", "b", "c", "d", "e", "f"])),
            "variants",
        ),
        (with("variants", json!(["x".repeat(101)])), "variants"),
        (with("user_id", json!(user)), "user_id"),
    ] {
        let reply = post(&api, user, COLLOCATIONS, &body).await;
        assert_eq!(errors(&reply)[0].0, field, "{body}");
    }
    let missing = post(&api, user, COLLOCATIONS, &json!({})).await;
    let named: Vec<String> = errors(&missing).into_iter().map(|(f, _)| f).collect();
    assert_eq!(named, ["phrase", "pattern", "meaning_vi"]);
    refused(
        &post(
            &api,
            user,
            COLLOCATIONS,
            &with("example", json!("We made a cake.")),
        )
        .await,
        "example",
        "PHRASE_NOT_IN_SENTENCE",
    );
    assert_eq!(
        items(&get(&api, user, COLLOCATIONS).await),
        [] as [Value; 0]
    );
}

#[tokio::test]
async fn f07_r20_collocations_are_listed_edited_and_deleted() {
    let api = api().await;
    let user = Uuid::now_v7();
    let mut made = Vec::new();
    for (phrase, pattern, l1) in [
        ("make progress", "verb_noun", "different"),
        ("heavy rain", "adj_noun", "same"),
        ("depend on", "verb_prep", "unknown"),
    ] {
        let body = json!({"phrase": phrase, "pattern": pattern, "meaning_vi": "n", "l1_match": l1});
        made.push(add(&api, user, body).await);
        api.clock.advance(1);
    }

    let page = get(&api, user, &format!("{COLLOCATIONS}?limit=2")).await;
    assert_eq!(phrases(&page), ["depend on", "heavy rain"]);
    assert_eq!(page["has_more"], true);
    let next = page["next_cursor"].as_str().unwrap();
    let rest = get(&api, user, &format!("{COLLOCATIONS}?limit=2&cursor={next}")).await;
    assert_eq!(phrases(&rest), ["make progress"]);
    assert_eq!(rest["has_more"], false);
    for (query, expected) in [
        ("q=RAIN", "heavy rain"),
        ("pattern=verb_prep", "depend on"),
        ("l1_match=different", "make progress"),
    ] {
        let page = get(&api, user, &format!("{COLLOCATIONS}?{query}")).await;
        assert_eq!(phrases(&page), [expected], "{query}");
    }
    for query in ["limit=0", "state=x", "pattern=x", "l1_match=x", "q="] {
        let reply = api.get_as(user, &format!("{COLLOCATIONS}?{query}")).await;
        assert_eq!(reply.status, 422, "{query}");
    }

    let target = path(&made[0]);
    let ops = json!({"ops": [
        {"field": "meaning_vi", "base_revision": 0, "value": "tiến xa"},
        {"field": "note", "base_revision": 0, "value": "Nghe trên tivi."},
        {"field": "listen", "base_revision": 0, "value": true},
        {"field": "variants", "base_revision": 0, "value": ["make headway"]},
        {"field": "l1_match", "base_revision": 0, "value": "same"},
        {"field": "register", "base_revision": 0, "value": "formal"},
        {"field": "topic", "base_revision": 0, "value": "education"},
        {"field": "wrong_pairing", "base_revision": 0, "value": "do progress"},
        {"field": "meaning_en", "base_revision": 0, "value": null},
    ]});
    let edited = patch(&api, user, &target, &ops).await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    let edited = edited.json();
    assert_eq!(edited["conflicts"], json!([]));
    let card = &edited["collocation"];
    assert_eq!(card["meaning"], json!({"vi": "tiến xa", "en": null}));
    assert_eq!(card["note"], "Nghe trên tivi.");
    assert_eq!(card["variants"], json!(["make headway"]));
    assert_eq!(card["l1_match"], "same");
    assert_eq!(card["wrong_pairing"], "do progress");
    assert_eq!(
        memories(card),
        [("read", true), ("listen", true), ("use", true)]
    );
    assert!(
        card["fields"]
            .as_array()
            .unwrap()
            .contains(&json!({"field": "note", "revision": 1}))
    );

    let stale = json!({"ops": [
        {"field": "note", "base_revision": 0, "value": "old device"},
        {"field": "state", "base_revision": 0, "value": "suspended"},
    ]});
    let partial = patch(&api, user, &target, &stale).await.json();
    assert_eq!(
        partial["conflicts"],
        json!([{"field": "note", "current_revision": 1}])
    );
    assert_eq!(partial["collocation"]["note"], "Nghe trên tivi.");
    assert_eq!(partial["collocation"]["state"], "suspended");
    let suspended = get(&api, user, &format!("{COLLOCATIONS}?state=suspended")).await;
    assert_eq!(phrases(&suspended), ["make progress"]);

    for (op, field) in [
        (
            json!({"field": "phrase", "base_revision": 0, "value": "x y"}),
            "ops[0]",
        ),
        (
            json!({"field": "pattern", "base_revision": 0, "value": "adj_noun"}),
            "ops[0]",
        ),
        (
            json!({"field": "meaning_vi", "base_revision": 1, "value": null}),
            "ops[0]",
        ),
        (
            json!({"field": "listen", "base_revision": 1, "value": "yes"}),
            "ops[0]",
        ),
        (json!({"field": "note", "base_revision": 1}), "ops[0]"),
    ] {
        let reply = patch(&api, user, &target, &json!({"ops": [op]})).await;
        assert_eq!(errors(&reply)[0].0, field);
    }

    let revision = get(&api, user, &target).await["revision"].as_i64().unwrap();
    let old = delete(&api, user, &format!("{target}?revision={}", revision - 1)).await;
    assert_eq!(
        (old.status, old.code().as_str()),
        (409, "DELETED_BUT_EDITED")
    );
    let gone = delete(&api, user, &format!("{target}?revision={revision}")).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
    assert_eq!(api.get_as(user, &target).await.status, 404);
    assert_eq!(items(&get(&api, user, COLLOCATIONS).await).len(), 2);
    let late = json!({"ops": [{"field": "note", "base_revision": 1, "value": "x"}]});
    let late = patch(&api, user, &target, &late).await;
    assert_eq!(late.code(), "DELETED_BUT_EDITED");

    // The phrase can be added again meanwhile; then the old one cannot come back.
    let second = add(&api, user, verb_noun("make progress")).await;
    let restore = format!("{target}/restore");
    refused(
        &post(&api, user, &restore, &json!({})).await,
        "collocation_id",
        "DUPLICATE",
    );
    let revision = second["revision"].as_i64().unwrap();
    let remove = format!("{}?revision={revision}", path(&second));
    assert_eq!(delete(&api, user, &remove).await.status, 204);
    let back = post(&api, user, &restore, &json!({})).await;
    assert_eq!(back.status, 200, "{}", back.text());
    assert_eq!(back.json()["note"], "Nghe trên tivi.");
}

#[tokio::test]
async fn f07_r20_another_learner_gets_404() {
    let api = api().await;
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    let mine = add(&api, user, verb_noun("make progress")).await;
    let session = start(&api, user).await;
    let theirs = add(&api, other, verb_noun("take part")).await;
    let their_session = start(&api, other).await;

    let target = path(&mine);
    let note = json!({"ops": [{"field": "note", "base_revision": 0, "value": "x"}]});
    for reply in [
        api.get_as(other, &target).await,
        patch(&api, other, &target, &note).await,
        delete(&api, other, &format!("{target}?revision=1")).await,
        post(&api, other, &format!("{target}/restore"), &json!({})).await,
        send(&api, other, &session, &answer_body(&items(&session)[0], "")).await,
        // Their own session with a phrase that is not theirs.
        send(
            &api,
            other,
            &their_session,
            &answer_body(&items(&session)[0], ""),
        )
        .await,
        // A phrase of theirs that is not in the session.
        send(
            &api,
            user,
            &session,
            &answer_body(&items(&their_session)[0], ""),
        )
        .await,
    ] {
        assert_eq!(reply.status, 404, "{}", reply.text());
    }
    assert_eq!(
        phrases(&get(&api, other, COLLOCATIONS).await),
        [theirs["phrase"].as_str().unwrap()]
    );
    assert_eq!(get(&api, user, &target).await["revision"], mine["revision"]);
    assert_eq!(get(&api, user, &target).await["step"], "notice");
}

#[tokio::test]
async fn f02_r18_collocation_calls_lock_during_an_exam() {
    let api = api().await;
    let user = Uuid::now_v7();
    let made = add(&api, user, verb_noun("make progress")).await;
    let session = start(&api, user).await;
    api.practice.open_exam(&[Uuid::now_v7()]);
    api.clock.advance(600);

    let target = path(&made);
    let note = json!({"ops": [{"field": "note", "base_revision": 0, "value": "x"}]});
    for reply in [
        api.get_as(user, COLLOCATIONS).await,
        post(&api, user, COLLOCATIONS, &verb_noun("take part")).await,
        api.get_as(user, &target).await,
        patch(&api, user, &target, &note).await,
        post(&api, user, &format!("{target}/restore"), &json!({})).await,
        post(&api, user, "/api/v1/collocations/sessions", &json!({})).await,
        send(&api, user, &session, &answer_body(&items(&session)[0], "")).await,
    ] {
        assert_eq!(
            (reply.status, reply.code().as_str()),
            (409, "EXAM_IN_PROGRESS"),
            "{}",
            reply.text()
        );
    }
    assert_eq!(api.get_as(user, PROGRESS).await.status, 200);
    let gone = delete(&api, user, &format!("{target}?revision=1")).await;
    assert_eq!(gone.status, 204, "{}", gone.text());
}

#[tokio::test]
async fn f07_r29_progress_counts() {
    let api = api().await;
    let user = Uuid::now_v7();
    let empty = json!({"learning": 0, "remembered": 0, "used_in_writing": 0, "wrong_pairs": []});
    assert_eq!(get(&api, user, PROGRESS).await, empty);

    add(&api, user, verb_noun("make progress")).await;
    add(&api, user, verb_noun("take part")).await;
    add(&api, user, verb_noun("pay attention")).await;
    let known = add(&api, user, verb_noun("do harm")).await;
    let ops = json!({"ops": [{"field": "state", "base_revision": 0, "value": "known"}]});
    assert_eq!(patch(&api, user, &path(&known), &ops).await.status, 200);

    let session = start(&api, user).await;
    assert_eq!(items(&session).len(), 3);
    assert_eq!(get(&api, user, PROGRESS).await["learning"], 3);
    let item = &items(&session)[0];
    let recall = {
        let contrast = answer(&api, user, &session, item, "").await["next"].clone();
        answer(&api, user, &session, &contrast, "").await["next"].clone()
    };
    for typed in ["do progress", "Do  Progress.", "have progress"] {
        let result = answer(&api, user, &session, &recall, typed).await;
        assert_eq!(result["correct"], false);
    }
    let progress = get(&api, user, PROGRESS).await;
    assert_eq!(
        progress["wrong_pairs"],
        json!([{"collocation_id": item["collocation_id"], "phrase": "make progress",
                "typed": "do progress", "count": 2}])
    );
    assert_eq!(
        (&progress["learning"], &progress["remembered"]),
        (&json!(3), &json!(1))
    );
    assert_eq!(get(&api, Uuid::now_v7(), PROGRESS).await, empty);

    // Remembered once the "use" memory is in long-term review.
    learn(&api, user, &session, &recall, "make progress").await;
    for _ in 0..3 {
        api.clock.advance(Duration::days(60).whole_seconds());
        let session = start(&api, user).await;
        let item = items(&session)
            .iter()
            .find(|item| item["collocation_id"] == progress["wrong_pairs"][0]["collocation_id"]);
        if let Some(item) = item {
            answer(&api, user, &session, item, "make progress").await;
        }
    }
    let progress = get(&api, user, PROGRESS).await;
    assert_eq!(progress["remembered"], 2, "{progress}");
    assert_eq!(progress["used_in_writing"], 0);
}

#[test]
fn f07_r20_the_collocation_migration_passes_the_lint() {
    let name = "20261225000001_learning_collocations.sql";
    let sql = include_str!("../migrations/20261225000001_learning_collocations.sql");
    assert_eq!(lint::check_contents(Service::Learning, name, sql), vec![]);
    assert_eq!(lint::check_file_name(name), Ok(()));
}
