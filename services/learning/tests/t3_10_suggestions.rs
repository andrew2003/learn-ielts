//! Phrases suggested from the learner's lessons (F07-R17, F07-R22): a lesson is read once in the
//! background, and only phrases the reference list has are kept.

#![cfg(test)]

use common::taxonomy::Skill;
use learning::ai_media::fake::PhraseBehaviour;
use learning::ai_media::{AiMediaError, FoundPhrase};
use learning::collocation_source::{self, SourceError};
use learning::content::{ContentError, SectionTranscript, TranscriptSentence};
use learning::store::graded_events::{self, GradedEvent, Kind, Mode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{api, post};
use crate::support::dictionary::fixture;

const PATH: &str = "/api/v1/collocations/suggestions";
const COUNT_KEYS: &str = "SELECT count(*) FROM collocation_source_keys";

async fn load_list(api: &Api) -> usize {
    let file = fixture("dante-sample.xml");
    collocation_source::import(&api.db.pool, file.as_slice())
        .await
        .unwrap()
}

async fn graded(api: &Api, user: Uuid, section: Uuid) {
    let event = GradedEvent {
        event_id: Uuid::now_v7(),
        kind: Kind::Graded,
        attempt_id: Uuid::now_v7(),
        user_id: user,
        grade_version: 1,
        correction_id: None,
        skill: Skill::Listening,
        mode: Mode::Practice,
        section_ids: vec![section],
        raw: 0,
        band: None,
        flags: Vec::new(),
        wrong_question_ids: Vec::new(),
        occurred_at: api.now(),
        received_at: api.now(),
    };
    let mut conn = api.db.pool.acquire().await.unwrap();
    graded_events::insert(&mut conn, &event).await.unwrap();
}

/// Scripts the text of every section; returns the sentence ids.
fn transcript(api: &Api, section: Uuid, sentences: &[&str]) -> Vec<Uuid> {
    let sentences: Vec<TranscriptSentence> = sentences
        .iter()
        .map(|text| TranscriptSentence {
            id: Uuid::now_v7(),
            part: 1,
            index: 0,
            text: (*text).to_owned(),
            speaker: None,
            start_ms: 0,
            end_ms: 1_000,
            question_numbers: Vec::new(),
            words: Vec::new(),
        })
        .collect();
    let ids = sentences.iter().map(|sentence| sentence.id).collect();
    api.content.answer(Ok(SectionTranscript {
        section_id: section,
        audio: Vec::new(),
        sentences,
    }));
    ids
}

fn found(phrase: &str, sentence_id: Uuid) -> FoundPhrase {
    FoundPhrase {
        phrase: phrase.to_owned(),
        pattern: "verb_noun".to_owned(),
        sentence_id,
        l1_match: "same".to_owned(),
        meaning_vi: format!("vi: meaning of {phrase}"),
        needs_check: false,
    }
}

async fn list(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, PATH).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

async fn sweep(api: &Api) {
    learning::suggestions::run_once(&api.state).await;
}

/// Makes the job, then reads its answer.
async fn read_lessons(api: &Api) {
    sweep(api).await;
    api.clock.advance(5);
    sweep(api).await;
}

fn phrases(body: &Value) -> Vec<&str> {
    let mut phrases: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["phrase"].as_str().unwrap())
        .collect();
    phrases.sort_unstable();
    phrases
}

#[tokio::test]
async fn f07_r22_only_listed_phrases_are_suggested() {
    let api = api().await;
    let (user, section) = (Uuid::now_v7(), Uuid::now_v7());
    graded(&api, user, section).await;
    let ids = transcript(
        &api,
        section,
        &[
            "  She made a decision and makes progress.  ",
            "We ate lunch in heavy rain.",
        ],
    );

    // Without the list there is nothing to check against, so nothing is read.
    assert_eq!(
        list(&api, user).await,
        json!({"items": [], "pending": false, "attribution": null})
    );
    sweep(&api).await;
    assert!(api.ai_media.collocation_jobs().is_empty());

    assert!(load_list(&api).await > 0);
    let body = list(&api, user).await;
    assert_eq!(
        body,
        json!({"items": [], "pending": true, "attribution": null})
    );

    let mut heavy = found("heavy rain", ids[1]);
    heavy.pattern = "adj_noun".to_owned();
    heavy.needs_check = true;
    let mut odd = found("make progress", ids[0]);
    odd.pattern = "no_such_pattern".to_owned();
    api.ai_media.behave_phrases(PhraseBehaviour::Done(vec![
        found("makes progress", ids[0]),
        found("made a decision", ids[0]),
        found("eat lunch", ids[1]),
        heavy,
        odd,
        found("tough decision", Uuid::now_v7()),
    ]));
    read_lessons(&api).await;

    let jobs = api.ai_media.collocation_jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!((jobs[0].user_id, jobs[0].section_id), (user, section));
    assert_eq!(
        jobs[0].sentences[0].text,
        "She made a decision and makes progress."
    );
    assert!(
        api.content
            .asked()
            .iter()
            .all(|(who, what, audio)| { (*who, *what, *audio) == (user, section, false) })
    );

    let body = list(&api, user).await;
    assert_eq!(body["pending"], false);
    assert_eq!(body["attribution"], "DANTE (Lexical Computing), CC BY 4.0");
    assert_eq!(
        phrases(&body),
        ["heavy rain", "made a decision", "makes progress"]
    );
    let item = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["phrase"] == "heavy rain")
        .unwrap();
    assert_eq!(
        *item,
        json!({
            "phrase": "heavy rain",
            "pattern": "adj_noun",
            "meaning_vi": "vi: meaning of heavy rain",
            "l1_match": "same",
            "evidence": "We ate lunch in heavy rain.",
            "source_ref": {"section_id": section, "sentence_id": ids[1]},
            "flags": ["NEEDS_CHECK"],
        })
    );

    // A phrase the learner has a card of is not suggested again.
    let card = json!({"phrase": "heavy rain", "pattern": "adj_noun", "meaning_vi": "mua to"});
    let made = post(&api, user, "/api/v1/collocations", &card).await;
    assert_eq!(made.status, 201, "{}", made.text());
    assert_eq!(
        phrases(&list(&api, user).await),
        ["made a decision", "makes progress"]
    );
}

#[tokio::test]
async fn f07_r22_each_section_is_scanned_once() {
    let api = api().await;
    let (user, other, section) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    load_list(&api).await;
    graded(&api, user, section).await;
    // A second attempt at the same section.
    api.clock.advance(1);
    graded(&api, user, section).await;
    let ids = transcript(&api, section, &["We make progress."]);
    api.ai_media
        .behave_phrases(PhraseBehaviour::Done(vec![found("make progress", ids[0])]));

    let (first, second) = tokio::join!(list(&api, user), list(&api, user));
    assert_eq!(
        (&first["pending"], &second["pending"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM collocation_scans").await,
        1
    );
    read_lessons(&api).await;
    list(&api, user).await;
    read_lessons(&api).await;
    assert_eq!(api.ai_media.collocation_jobs().len(), 1);
    assert_eq!(phrases(&list(&api, user).await), ["make progress"]);

    assert_eq!(
        list(&api, other).await,
        json!({"items": [], "pending": false, "attribution": null})
    );

    api.practice.open_exam(&[Uuid::now_v7()]);
    api.clock.advance(600);
    let reply = api.get_as(user, PATH).await;
    assert_eq!(reply.status, 409, "{}", reply.text());
}

#[tokio::test]
async fn f07_r22_only_the_latest_lessons_are_read() {
    let api = api().await;
    let user = Uuid::now_v7();
    load_list(&api).await;
    let sections: Vec<Uuid> = (0..4).map(|_| Uuid::now_v7()).collect();
    for section in &sections {
        graded(&api, user, *section).await;
        api.clock.advance(60);
    }
    list(&api, user).await;
    let queued: Vec<Uuid> =
        sqlx::query_scalar("SELECT section_id FROM collocation_scans ORDER BY section_id")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(queued, sections[1..]);
}

#[tokio::test]
async fn f07_r22_a_lesson_that_cannot_be_read_is_given_up() {
    let api = api().await;
    let (user, section) = (Uuid::now_v7(), Uuid::now_v7());
    load_list(&api).await;
    graded(&api, user, section).await;
    transcript(&api, section, &["We make progress."]);
    api.ai_media
        .behave_phrases(PhraseBehaviour::Create(AiMediaError::Unavailable));
    list(&api, user).await;
    sweep(&api).await;
    assert_eq!(api.content.asked().len(), 1);
    // It waits before the next try.
    sweep(&api).await;
    assert_eq!(api.content.asked().len(), 1);
    for _ in 0..9 {
        api.clock.advance(3_600);
        sweep(&api).await;
    }
    assert_eq!(api.content.asked().len(), 10);
    assert_eq!(list(&api, user).await["pending"], false);

    // A section that is no longer the learner's to read is done at once.
    let gone = Uuid::now_v7();
    api.content.answer(Err(ContentError::NotFound));
    graded(&api, user, gone).await;
    assert_eq!(list(&api, user).await["pending"], true);
    sweep(&api).await;
    assert_eq!(list(&api, user).await["pending"], false);
    assert!(api.ai_media.collocation_jobs().is_empty());
}

#[tokio::test]
async fn f07_r17_the_collocation_source_import_replaces() {
    let api = api().await;
    let phrases = load_list(&api).await;
    let rows = api.db.count(COUNT_KEYS).await;
    assert_eq!(rows, i64::try_from(phrases).unwrap());
    assert_eq!(load_list(&api).await, phrases);
    assert_eq!(api.db.count(COUNT_KEYS).await, rows);

    let mut keys: Vec<(String, bool)> =
        sqlx::query_as("SELECT key, any_order FROM collocation_source_keys")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    keys.sort();
    let keys: Vec<(&str, bool)> = keys
        .iter()
        .map(|(key, turn)| (key.as_str(), *turn))
        .collect();
    let mut expected = [
        ("acid rain", false),
        ("awareness of", true),
        ("awareness raise", true),
        ("decision make", true),
        ("decision tough", true),
        ("heavy rain", true),
        ("make progress", true),
        ("on no account", false),
        ("progress steady", true),
        ("r d account", false),
        ("raise awareness of", false),
        ("take into account", false),
    ];
    expected.sort_unstable();
    assert_eq!(keys, expected);

    let file = fixture("dante-sample.xml");
    let cut = &file[..file.len() / 2];
    for broken in [cut, b"<Dictionary><Entry></Dictionary>".as_slice()] {
        let refused = collocation_source::import(&api.db.pool, broken).await;
        assert!(matches!(refused, Err(SourceError::Broken)), "{refused:?}");
    }
    let empty = b"<Dictionary xmlns=\"urn:NEID\"></Dictionary>".as_slice();
    let refused = collocation_source::import(&api.db.pool, empty).await;
    assert!(matches!(refused, Err(SourceError::NoPhrase)), "{refused:?}");
    assert_eq!(api.db.count(COUNT_KEYS).await, rows);
}
