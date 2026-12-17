//! The sentence a learner writes with a new phrase is checked in the background (F07-R23). The
//! check never changes a step or a schedule.

#![cfg(test)]

use learning::ai_media::fake::CheckBehaviour;
use learning::ai_media::{AiMediaError, Checked};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::api;
use crate::support::collocations::{
    COLLOCATIONS, add, answer, answer_body, items, send, start, verb_noun,
};

const COUNT: &str = "SELECT count(*) FROM collocation_sentence_checks";

async fn sweep(api: &Api) {
    learning::sentence_checks::run_once(&api.state).await;
}

/// A new phrase taken up to the step where the learner writes their own sentence.
async fn to_produce(api: &Api, user: Uuid) -> (Value, Value, Value) {
    let card = add(api, user, verb_noun("make progress")).await;
    let session = start(api, user).await;
    let mut item = items(&session)[0].clone();
    while item["step"] != "produce" {
        let value = match item["step"].as_str().unwrap() {
            "notice" => "",
            _ => "make progress",
        };
        item = answer(api, user, &session, &item, value).await["next"].clone();
    }
    (card, session, item)
}

async fn check_of(api: &Api, user: Uuid, card: &Value) -> Value {
    let path = format!("{COLLOCATIONS}/{}", card["id"].as_str().unwrap());
    let reply = api.get_as(user, &path).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["sentence_check"].clone()
}

fn needs_work() -> Checked {
    Checked {
        verdict: "needs_work".to_owned(),
        comment_vi: "vi: missing article.".to_owned(),
        comment_en: "An article is missing.".to_owned(),
        suggestion: Some("I make a lot of progress.".to_owned()),
    }
}

#[tokio::test]
async fn f07_r23_the_sentence_is_checked_once() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (card, session, produce) = to_produce(&api, user).await;
    assert_eq!(check_of(&api, user, &card).await, Value::Null);

    let sentence = "I make progress every day.";
    let body = answer_body(&produce, sentence);
    let first = send(&api, user, &session, &body).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(first.json()["correct"], true);
    let again = send(&api, user, &session, &body).await;
    assert_eq!(again.status, 200);
    assert_eq!(api.db.count(COUNT).await, 1);
    let pending = json!({"sentence": sentence, "state": "pending", "label": "AI"});
    assert_eq!(check_of(&api, user, &card).await, pending);

    api.ai_media.behave_check(CheckBehaviour::Pending);
    sweep(&api).await;
    api.clock.advance(5);
    sweep(&api).await;
    let jobs = api.ai_media.check_jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(
        (
            jobs[0].user_id,
            jobs[0].phrase.as_str(),
            jobs[0].sentence.as_str()
        ),
        (user, "make progress", sentence)
    );
    assert_eq!(check_of(&api, user, &card).await, pending);

    api.ai_media
        .behave_check(CheckBehaviour::Done(needs_work()));
    api.clock.advance(5);
    sweep(&api).await;
    assert_eq!(
        check_of(&api, user, &card).await,
        json!({
            "sentence": sentence,
            "state": "ready",
            "verdict": "needs_work",
            "comment": {"vi": "vi: missing article.", "en": "An article is missing."},
            "suggestion": "I make a lot of progress.",
            "label": "AI",
        })
    );
    assert_eq!(api.ai_media.check_jobs().len(), 1);

    // Nobody else reads it.
    let path = format!("{COLLOCATIONS}/{}", card["id"].as_str().unwrap());
    assert_eq!(api.get_as(Uuid::now_v7(), &path).await.status, 404);
}

#[tokio::test]
async fn f07_r23_a_sentence_without_the_phrase_is_not_checked() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (_, session, produce) = to_produce(&api, user).await;
    let result = answer(&api, user, &session, &produce, "I like it.").await;
    assert_eq!(result["correct"], false);
    assert_eq!(api.db.count(COUNT).await, 0);
}

#[tokio::test]
async fn f07_r23_twenty_sentences_are_checked_a_day() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (card, session, produce) = to_produce(&api, user).await;
    let id: Uuid = card["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "INSERT INTO collocation_sentence_checks (user_id, card_id, op_id, sentence, state, \
         study_day, next_at, created_at) \
         SELECT $1, $2, gen_random_uuid(), 'x', 'failed', (($3::timestamptz AT TIME ZONE 'UTC') + interval '7 hours')::date, \
         $3, $3 FROM generate_series(1, 20)",
    )
    .bind(user)
    .bind(id)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();

    // The step passes all the same.
    let result = answer(&api, user, &session, &produce, "I make progress.").await;
    assert_eq!(result["correct"], true);
    assert_eq!(result["session_done"], true);
    assert_eq!(api.db.count(COUNT).await, 20);
}

#[tokio::test]
async fn f07_r23_a_check_that_cannot_be_done_is_marked_failed() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (card, session, produce) = to_produce(&api, user).await;
    answer(&api, user, &session, &produce, "I make progress.").await;

    api.ai_media
        .behave_check(CheckBehaviour::Create(AiMediaError::Unavailable));
    sweep(&api).await;
    assert_eq!(check_of(&api, user, &card).await["state"], "pending");
    // No usable answer of the model is final.
    api.ai_media.behave_check(CheckBehaviour::Empty);
    api.clock.advance(3_600);
    sweep(&api).await;
    api.clock.advance(5);
    sweep(&api).await;
    let check = check_of(&api, user, &card).await;
    assert_eq!(
        check,
        json!({"sentence": "I make progress.", "state": "failed", "label": "AI"})
    );
    assert_eq!(api.ai_media.check_jobs().len(), 1);
}
