//! `GET /api/v1/dictionary/lookup` (F07-R02, R16, R17, F02-R08).

use axum::body::Body;
use axum::http::Request;
use learning::dictionary::Source;
use learning::practice::{ActiveExam, PracticeError};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use crate::support::dictionary::{file_of, fixture, load, load_fixtures};
use crate::support::{Api, Reply};

const PATH: &str = "/api/v1/dictionary/lookup";

async fn api() -> Api {
    let api = Api::new().await;
    api.practice.answer(Ok(ActiveExam::default()));
    api
}

async fn loaded() -> Api {
    let api = api().await;
    load_fixtures(&api.db.pool, api.now()).await;
    api
}

fn encoded(text: &str) -> String {
    text.bytes().map(|byte| format!("%{byte:02X}")).collect()
}

async fn ask(api: &Api, user_id: Uuid, word: &str) -> Reply {
    api.get_as(user_id, &format!("{PATH}?q={}", encoded(word)))
        .await
}

async fn lookup(api: &Api, word: &str) -> Value {
    let reply = ask(api, Uuid::now_v7(), word).await;
    assert_eq!(reply.status, 200, "{word}: {}", reply.text());
    reply.json()
}

fn names(value: &Value) -> Vec<String> {
    value["attribution"]
        .as_array()
        .unwrap()
        .iter()
        .map(|credit| credit["source"].as_str().unwrap().to_owned())
        .collect()
}

/// `(headword, pos)` of every entry.
fn headwords(value: &Value) -> Vec<(String, String)> {
    value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["headword"].as_str().unwrap().to_owned(),
                entry["pos"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(word, pos)| ((*word).to_owned(), (*pos).to_owned()))
        .collect()
}

#[tokio::test]
async fn f07_r17_lookup_credits_the_sources_used() {
    let api = api().await;
    for source in [Source::ViWiktionary, Source::CmuDict] {
        load(&api.db.pool, source, &fixture(file_of(source)), api.now())
            .await
            .unwrap();
    }

    let found = lookup(&api, "cat").await;
    assert_eq!(found["query"], "cat");
    // Only CMUdict has the American sound of this word.
    assert_eq!(found["entries"][0]["ipa_us"], "k\u{e6}t");
    assert_eq!(
        found["attribution"],
        json!([
            {"source": "Vietnamese Wiktionary (kaikki.org)", "licence": "CC BY-SA 4.0",
             "url": "https://creativecommons.org/licenses/by-sa/4.0/"},
            {"source": "CMU Pronouncing Dictionary", "licence": "BSD-2-Clause",
             "url": "https://github.com/cmusphinx/cmudict/blob/master/LICENSE"},
        ])
    );

    let unknown = lookup(&api, "zzzzzzzz").await;
    assert_eq!(
        unknown,
        json!({"query": "zzzzzzzz", "entries": [], "suggestions": [], "attribution": []})
    );
}

#[tokio::test]
async fn f07_r02_lookup_merges_the_sources() {
    let api = loaded().await;

    let found = lookup(&api, "  Curator ").await;
    assert_eq!(found["query"], "Curator");
    assert_eq!(headwords(&found), pairs(&[("curator", "noun")]));
    let entry = &found["entries"][0];
    let senses = entry["senses"].as_array().unwrap();
    // The Vietnamese edition first, then the English one.
    assert_eq!(senses.len(), 2);
    assert!(senses[0]["meaning"]["en"].is_null() && senses[0]["meaning"]["vi"].is_string());
    assert_eq!(
        senses[1]["meaning"]["en"],
        "A person who looks after a museum collection."
    );
    assert_eq!(
        senses[1]["examples"],
        json!(["The curator opened the new gallery."])
    );
    for sense in senses {
        assert_eq!(sense["cefr"], "C1");
        assert!(Uuid::parse_str(sense["sense_id"].as_str().unwrap()).is_ok());
    }
    assert_eq!(entry["ipa_uk"], "kj\u{28a}\u{259}\u{2c8}re\u{26a}t\u{259}");
    assert_eq!(entry["ipa_us"], "\u{2c8}kj\u{28a}re\u{26a}t\u{259}r");
    assert_eq!(entry["word_family"], json!(["curate", "curation"]));
    assert_eq!(
        entry["cambridge_url"],
        "https://dictionary.cambridge.org/dictionary/english/curator"
    );
    // CMUdict has the word, but nothing of it is shown.
    assert_eq!(
        names(&found),
        [
            "English Wiktionary (kaikki.org)",
            "Vietnamese Wiktionary (kaikki.org)",
            "Octanove Vocabulary Profile C1/C2"
        ]
    );
    assert_eq!(found["suggestions"], json!([]));

    // Each part of speech has its own sound and level.
    let record = lookup(&api, "record").await;
    assert_eq!(
        headwords(&record),
        pairs(&[("record", "noun"), ("record", "verb")])
    );
    assert_ne!(
        record["entries"][0]["ipa_uk"],
        record["entries"][1]["ipa_uk"]
    );
    assert_eq!(record["entries"][0]["senses"][0]["cefr"], "B1");
    assert!(record["entries"][1]["senses"][0]["cefr"].is_null());

    let phrase = lookup(&api, "Car  Park").await;
    assert_eq!(
        phrase["entries"][0]["cambridge_url"],
        "https://dictionary.cambridge.org/dictionary/english/car-park"
    );
    assert!(phrase["entries"][0]["ipa_us"].is_null());
}

#[tokio::test]
async fn f07_r02_lookup_follows_alternative_spelling_and_forms() {
    let api = loaded().await;

    let found = lookup(&api, "analyse").await;
    assert_eq!(headwords(&found), pairs(&[("analyse", "verb")]));
    let entry = &found["entries"][0];
    let english: Vec<&Value> = entry["senses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sense| &sense["meaning"]["en"])
        .collect();
    assert_eq!(
        english,
        [&Value::Null, &json!("To examine something in detail.")]
    );
    assert_eq!(entry["ipa_uk"], "\u{2c8}\u{e6}n.\u{259}.la\u{26a}z");
    assert!(entry["ipa_us"].is_string());
    assert_eq!(entry["senses"][0]["cefr"], "B1");
    assert_eq!(
        entry["cambridge_url"],
        "https://dictionary.cambridge.org/dictionary/english/analyse"
    );

    // The lemma's entries under the lemma, in the order the source lists them.
    let form = lookup(&api, "studies").await;
    assert_eq!(
        headwords(&form),
        pairs(&[("study", "verb"), ("study", "noun")])
    );
}

#[tokio::test]
async fn f07_r02_a_colloquial_spelling_keeps_its_own_meaning() {
    let api = api().await;
    let lines = concat!(
        "{\"word\": \"an\", \"pos\": \"article\", \"lang_code\": \"en\", \"senses\": ",
        "[{\"glosses\": [\"One; any.\"]}]}\n",
        "{\"word\": \"an\", \"pos\": \"conj\", \"lang_code\": \"en\", \"senses\": ",
        "[{\"glosses\": [\"Pronunciation spelling of and.\"], ",
        "\"tags\": [\"alt-of\", \"pronunciation-spelling\"], \"alt_of\": [{\"word\": \"and\"}]}]}\n",
        "{\"word\": \"and\", \"pos\": \"conj\", \"lang_code\": \"en\", \"senses\": ",
        "[{\"glosses\": [\"Used to join words.\"]}]}\n",
    );
    load(
        &api.db.pool,
        Source::EnWiktionary,
        lines.as_bytes(),
        api.now(),
    )
    .await
    .unwrap();

    let found = lookup(&api, "an").await;
    assert_eq!(headwords(&found), pairs(&[("an", "determiner")]));
    assert_eq!(
        found["entries"][0]["senses"][0]["meaning"]["en"],
        "One; any."
    );
    assert_eq!(found["entries"][0]["senses"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn f07_r02_misspelling_is_suggested_not_corrected() {
    let api = loaded().await;

    for (typo, word) in [
        ("curatr", "curator"),
        ("recieve", "receive"),
        ("cta", "cat"),
    ] {
        let found = lookup(&api, typo).await;
        assert_eq!(found["entries"], json!([]), "{typo}");
        assert_eq!(found["suggestions"][0], word, "{typo}");
        assert!(!names(&found).is_empty(), "{typo}");
    }
    assert_eq!(lookup(&api, "zebrra").await["suggestions"], json!([]));

    // A new import brings new words to suggest.
    api.clock.advance(60);
    let zebra = "{\"word\": \"zebra\", \"pos\": \"noun\", \"lang_code\": \"en\", \"senses\": \
                 [{\"glosses\": [\"A striped animal.\"], \
                 \"translations\": [{\"code\": \"vi\", \"word\": \"x\"}]}]}\n";
    load(
        &api.db.pool,
        Source::EnWiktionary,
        zebra.as_bytes(),
        api.now() + Duration::seconds(1),
    )
    .await
    .unwrap();
    assert_eq!(
        lookup(&api, "zebrra").await["suggestions"],
        json!(["zebra"])
    );
}

#[tokio::test]
async fn f07_r02_vietnamese_suggests_english() {
    let api = loaded().await;
    let queries: Value = serde_json::from_slice(&fixture("queries.json")).unwrap();

    for case in [
        "with_marks",
        "without_marks",
        "shared_word",
        "other_marks",
        "bracketed_words_are_not_terms",
    ] {
        let query = queries[case]["query"].as_str().unwrap();
        let found = lookup(&api, query).await;
        assert_eq!(found["entries"], json!([]), "{case}");
        assert_eq!(found["suggestions"], queries[case]["expected"], "{case}");
    }
    let long = queries["meaning_of_more_than_five_words"].as_str().unwrap();
    assert_eq!(lookup(&api, long).await["suggestions"], json!([]));
}

#[tokio::test]
async fn f02_r08_lookup_is_closed_during_an_exam() {
    let api = loaded().await;
    let (examinee, other, later) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    // Any section: the word may be in the exam whatever it covers.
    api.practice.open_exam(&[Uuid::now_v7()]);
    let closed = ask(&api, examinee, "curator").await;
    assert_eq!(closed.status, 409);
    assert_eq!(closed.code(), "EXAM_IN_PROGRESS");
    assert!(closed.json()["entries"].is_null());
    assert_eq!(closed.header("cache-control").as_deref(), Some("no-store"));

    api.practice.answer(Ok(ActiveExam::default()));
    assert_eq!(ask(&api, other, "curator").await.status, 200);

    api.practice.answer(Err(PracticeError::Unavailable));
    assert_eq!(ask(&api, later, "curator").await.status, 200);
    // What is known about the learner in an exam still holds.
    assert_eq!(ask(&api, examinee, "curator").await.status, 409);

    api.practice.answer(Ok(ActiveExam::default()));
    api.lock.forget(examinee);
    assert_eq!(ask(&api, examinee, "curator").await.status, 200);
}

#[tokio::test]
async fn f07_r02_lookup_checks_the_query() {
    let api = loaded().await;
    let user = Uuid::now_v7();

    let anonymous = api
        .send(
            Request::get(format!("{PATH}?q=cat"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(anonymous.status, 401);

    let long = "a".repeat(61);
    for query in [
        String::new(),
        "?q=".to_owned(),
        "?q=%20%20".to_owned(),
        format!("?q={long}"),
        "?q=ca%01t".to_owned(),
        "?q=ca%00t".to_owned(),
    ] {
        let reply = api.get_as(user, &format!("{PATH}{query}")).await;
        assert_eq!(reply.status, 422, "{query:?}");
        assert_eq!(reply.json()["errors"][0]["field"], "q", "{query:?}");
    }
    let sixty = format!("{PATH}?q=%20{}%20", "a".repeat(60));
    assert_eq!(api.get_as(user, &sixty).await.status, 200);
}
