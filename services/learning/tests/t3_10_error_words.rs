//! A word got wrong in a test becomes one card of today's review (F07-R01, F07-R03, F09-R08).

#![cfg(test)]

use common::events::{Outcome, handle_delivery};
use learning::events::error_recorded::{ERROR_WORDS_CONSUMER, ErrorRecordedHandler};
use learning::practice::{AttemptDetail, DetailError, DetailQuestion, Evidence};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::cards::{CARDS, api, delete, path, post, read, word};
use crate::support::{Api, attempt_detail, context, delivery, detail_question};

const SUBJECT: &str = "learning.error.recorded.v1";
const SENTENCE: &str = "The talk was about the environment near the harbour.";

fn asked(number: i32, given: &str, accepted: &[&str]) -> DetailQuestion {
    let mut question = detail_question(number, false, json!(given), accepted);
    question.evidence = Some(Evidence {
        text: SENTENCE.to_owned(),
        start_ms: Some(1_000),
        end_ms: Some(4_000),
    });
    question
}

/// A graded attempt whose wrong answers are error rows.
async fn graded(api: &Api, user: Uuid, questions: Vec<DetailQuestion>) -> AttemptDetail {
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    detail
}

async fn error_of(api: &Api, detail: &AttemptDetail, index: usize) -> Uuid {
    sqlx::query_scalar("SELECT id FROM error_instances WHERE user_id = $1 AND question_id = $2")
        .bind(detail.user_id)
        .bind(detail.questions[index].question_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn set_cause(api: &Api, error: Uuid, cause: &str) {
    sqlx::query("UPDATE error_instances SET cause = $2 WHERE id = $1")
        .bind(error)
        .bind(cause)
        .execute(&api.db.pool)
        .await
        .unwrap();
}

/// The event of an error row, as the consumer takes it.
async fn deliver(api: &Api, user: Uuid, error: Uuid, event: Uuid) -> Outcome {
    let payload = json!({
        "error_id": error,
        "pattern_id": Uuid::now_v7(),
        "code": "FORM_COMPLETION",
        "cause": "SPELLING",
        "skill": "listening",
        "mode": "exam",
    });
    handle_delivery(
        &api.db.pool,
        ERROR_WORDS_CONSUMER,
        &delivery(SUBJECT, event, Some(user), &payload),
        &ErrorRecordedHandler::new(api.state.clock.clone()),
        &context(),
    )
    .await
    .unwrap()
}

async fn sweep(api: &Api) {
    learning::error_words::run_once(&api.state).await;
}

/// `(headword, id)` of the live word cards, by word.
async fn cards_of(api: &Api, user: Uuid) -> Vec<(String, Uuid)> {
    sqlx::query_as(
        "SELECT headword, id FROM cards WHERE user_id = $1 AND deleted_at IS NULL \
         AND kind = 'word' ORDER BY headword",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

fn words(cards: &[(String, Uuid)]) -> Vec<&str> {
    cards.iter().map(|(word, _)| word.as_str()).collect()
}

async fn states(api: &Api, user: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT state FROM error_words WHERE user_id = $1 ORDER BY state")
        .bind(user)
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
}

async fn queued(api: &Api, user: Uuid) -> Vec<(String, String)> {
    let reply = api.get_as(user, "/api/v1/reviews/queue").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["card_id"].as_str().unwrap().to_owned(),
                item["memory"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn f07_r01_one_error_one_word_card() {
    let api = api().await;
    let user = Uuid::now_v7();
    let detail = graded(&api, user, vec![asked(1, "enviroment", &["environment"])]).await;
    let error = error_of(&api, &detail, 0).await;
    let event = Uuid::now_v7();

    assert_eq!(deliver(&api, user, error, event).await, Outcome::Processed);
    assert_eq!(deliver(&api, user, error, event).await, Outcome::Duplicate);
    sweep(&api).await;
    // The same error, its key reviewed: `practice` makes a second event for it.
    deliver(&api, user, error, Uuid::now_v7()).await;
    sweep(&api).await;

    let cards = cards_of(&api, user).await;
    assert_eq!(words(&cards), ["environment"]);
    assert_eq!(states(&api, user).await, ["done"]);
    let card = read(&api, user, &json!({"id": cards[0].1})).await;
    let origin: String = sqlx::query_scalar("SELECT origin FROM cards WHERE user_id = $1")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(origin, "error");
    let contexts = card["contexts"].as_array().unwrap();
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0]["sentence"], SENTENCE);
    assert_eq!(contexts[0]["source_kind"], "error");
    assert_eq!(contexts[0]["section_id"], json!(detail.section_id));
    assert_eq!(contexts[0]["attempt_id"], json!(detail.attempt_id));
    assert_eq!(contexts[0]["start_ms"], 1_000);

    let gone = format!("{}?revision={}", path(&card), card["revision"]);
    let reply = delete(&api, user, &gone).await;
    assert!(reply.status < 300, "{}", reply.text());
    deliver(&api, user, error, Uuid::now_v7()).await;
    sweep(&api).await;
    assert_eq!(cards_of(&api, user).await, Vec::new());
}

#[tokio::test]
async fn f07_r01_only_spelling_and_unknown_words_become_cards() {
    let api = api().await;
    let user = Uuid::now_v7();
    let accepted: [&[&str]; 10] = [
        &["harbour"],
        &["museum"],
        &["library"],
        &["station"],
        &["garden"],
        &["B"],
        &["9.30"],
        &["one two three four five"],
        &["a RIVER"],
        &["7", "sea lion"],
    ];
    let questions = (1..)
        .zip(accepted)
        .map(|(number, accepted)| asked(number, "x", accepted))
        .collect();
    let detail = graded(&api, user, questions).await;
    let mut errors = Vec::new();
    for index in 0..detail.questions.len() {
        let error = error_of(&api, &detail, index).await;
        set_cause(&api, error, "SPELLING").await;
        errors.push(error);
    }
    set_cause(&api, errors[0], "TRAP").await;
    set_cause(&api, errors[1], "NOT_HEARD").await;
    set_cause(&api, errors[8], "UNKNOWN_WORD").await;
    for (error, change) in [
        (
            errors[2],
            "UPDATE error_instances SET excluded_reason = 'POOR_AUDIO' WHERE id = $1",
        ),
        (
            errors[3],
            "UPDATE error_instances SET disputed_at = now() WHERE id = $1",
        ),
        (
            errors[4],
            "UPDATE error_instances SET removed_at = now() WHERE id = $1",
        ),
    ] {
        sqlx::query(change)
            .bind(error)
            .execute(&api.db.pool)
            .await
            .unwrap();
    }

    for error in &errors {
        deliver(&api, user, *error, Uuid::now_v7()).await;
    }
    // An error that does not exist is dropped as well.
    deliver(&api, user, Uuid::now_v7(), Uuid::now_v7()).await;
    sweep(&api).await;

    assert_eq!(words(&cards_of(&api, user).await), ["river", "sea lion"]);
    let states = states(&api, user).await;
    assert_eq!(states.iter().filter(|state| *state == "skipped").count(), 9);
    assert_eq!(states.iter().filter(|state| *state == "done").count(), 2);
}

#[tokio::test]
async fn f07_r03_a_known_word_comes_back_today() {
    let api = api().await;
    let user = Uuid::now_v7();
    let due = word(&api, user, "environment").await;
    let suspended = word(&api, user, "harbour").await;
    let reviewed_at = api.now().format(&Rfc3339).unwrap();
    let items: Vec<Value> = [&due, &suspended]
        .iter()
        .flat_map(|card| {
            let reviewed_at = reviewed_at.clone();
            ["read", "listen"].map(|memory| {
                json!({
                    "op_id": Uuid::now_v7(),
                    "card_id": card["id"],
                    "memory": memory,
                    "game": "flashcard",
                    "rating": "easy",
                    "elapsed_ms": 1500,
                    "reviewed_at": reviewed_at,
                })
            })
        })
        .collect();
    let reply = post(&api, user, "/api/v1/sync/reviews", &json!({"items": items})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let reply = post(
        &api,
        user,
        &format!("{}/state", path(&suspended)),
        &json!({"state": "suspended"}),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(queued(&api, user).await, Vec::new());
    let before = read(&api, user, &suspended).await;

    let detail = graded(
        &api,
        user,
        vec![
            asked(1, "enviroment", &["environment"]),
            asked(2, "harbor", &["harbour"]),
        ],
    )
    .await;
    for index in 0..2 {
        let error = error_of(&api, &detail, index).await;
        set_cause(&api, error, "SPELLING").await;
        deliver(&api, user, error, Uuid::now_v7()).await;
    }
    api.clock.advance(1);
    sweep(&api).await;

    let id = due["id"].as_str().unwrap().to_owned();
    let mut today = queued(&api, user).await;
    today.sort();
    assert_eq!(
        today,
        [(id.clone(), "listen".to_owned()), (id, "read".to_owned())]
    );
    assert_eq!(api.db.count("SELECT count(*) FROM reviews").await, 4);
    let due = read(&api, user, &due).await;
    assert_eq!(due["contexts"][0]["sentence"], SENTENCE);
    let after = read(&api, user, &suspended).await;
    assert_eq!(after["state"], "suspended");
    assert_eq!(after["memories"], before["memories"]);
    assert_eq!(after["contexts"][0]["sentence"], SENTENCE);
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 2);
    assert_eq!(api.get_as(user, CARDS).await.status, 200);
}

#[tokio::test]
async fn f07_r01_an_error_of_another_user_makes_nothing() {
    let api = api().await;
    let (owner, other) = (Uuid::now_v7(), Uuid::now_v7());
    let detail = graded(&api, owner, vec![asked(1, "enviroment", &["environment"])]).await;
    let error = error_of(&api, &detail, 0).await;

    deliver(&api, other, error, Uuid::now_v7()).await;
    sweep(&api).await;

    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 0);
    assert_eq!(states(&api, other).await, ["skipped"]);
    assert_eq!(states(&api, owner).await, Vec::<String>::new());
    assert!(
        api.practice
            .detail_calls()
            .iter()
            .all(|(user, ..)| *user == owner)
    );
}

#[tokio::test]
async fn f07_r01_practice_down_is_retried() {
    let api = api().await;
    let user = Uuid::now_v7();
    let detail = graded(&api, user, vec![asked(1, "enviroment", &["environment"])]).await;
    let error = error_of(&api, &detail, 0).await;
    deliver(&api, user, error, Uuid::now_v7()).await;
    api.practice
        .fail_detail(detail.attempt_id, 1, DetailError::Unavailable);

    sweep(&api).await;
    assert_eq!(cards_of(&api, user).await, Vec::new());
    assert_eq!(states(&api, user).await, ["pending"]);
    let calls = api.practice.detail_calls().len();
    // Not asked again before the wait is over.
    sweep(&api).await;
    assert_eq!(api.practice.detail_calls().len(), calls);

    api.practice.serve_detail(detail.clone());
    api.clock.advance(31);
    sweep(&api).await;

    let cards = cards_of(&api, user).await;
    assert_eq!(words(&cards), ["environment"]);
    let card = read(&api, user, &json!({"id": cards[0].1})).await;
    assert_eq!(card["contexts"][0]["sentence"], SENTENCE);
}

#[tokio::test]
async fn f09_r08_a_later_diagnosis_adds_the_word() {
    let api = api().await;
    let user = Uuid::now_v7();
    let detail = graded(&api, user, vec![asked(1, "x", &["environment"])]).await;
    let error = error_of(&api, &detail, 0).await;
    deliver(&api, user, error, Uuid::now_v7()).await;
    sweep(&api).await;
    assert_eq!(states(&api, user).await, ["skipped"]);
    assert_eq!(cards_of(&api, user).await, Vec::new());

    let reply = post(
        &api,
        user,
        &format!(
            "/api/v1/attempts/{}/diagnoses/{}",
            detail.attempt_id, detail.questions[0].question_id
        ),
        &json!({
            "op_id": Uuid::now_v7(),
            "user_answer": null,
            "replays": 0,
            "speed": 1.0,
            "keyword_checks": [],
            "blank_reason": null,
            "guessed": false,
            "final_cause": "SPELLING",
            "duration_ms": 41_000,
        }),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    sweep(&api).await;

    assert_eq!(words(&cards_of(&api, user).await), ["environment"]);
    assert_eq!(states(&api, user).await, ["done"]);
}

#[tokio::test]
async fn f09_r08_a_diagnosis_during_a_sweep_is_not_lost() {
    use learning::store::error_words as line;

    let api = api().await;
    let user = Uuid::now_v7();
    let error = Uuid::now_v7();
    let now = api.now();
    let mut conn = api.db.pool.acquire().await.unwrap();
    line::ask_again(&mut conn, user, error, now).await.unwrap();
    let claimed = line::claim(&api.db.pool, now, now + time::Duration::minutes(5), 10)
        .await
        .unwrap();
    let mine = claimed.iter().find(|row| row.error_id == error).unwrap();

    line::ask_again(&mut conn, user, error, now).await.unwrap();
    line::finish(&mut conn, mine, None).await.unwrap();

    assert_eq!(states(&api, user).await, ["pending"]);
}
