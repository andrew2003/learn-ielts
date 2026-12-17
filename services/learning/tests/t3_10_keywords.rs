//! The keyword step of the diagnosis: which words are asked, and the cards of those the learner
//! did not know (F03-R10, F03-R18, F07-R01).

#![cfg(test)]

use learning::practice::{AttemptDetail, DetailQuestion, Evidence};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::cards::{api, word};
use crate::support::{Api, attempt_detail, detail_question};

const SENTENCE: &str = "Researchers measured rainfall beside the ancient monument yesterday.";

fn asked() -> DetailQuestion {
    let mut question = detail_question(1, false, json!("x"), &["yesterday"]);
    question.evidence = Some(Evidence {
        text: SENTENCE.to_owned(),
        start_ms: Some(2_000),
        end_ms: Some(6_000),
    });
    question
}

async fn graded(api: &Api, user: Uuid) -> AttemptDetail {
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], vec![asked()], api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    detail
}

fn url(detail: &AttemptDetail) -> String {
    format!(
        "/api/v1/attempts/{}/diagnoses/{}",
        detail.attempt_id, detail.questions[0].question_id
    )
}

async fn shown(api: &Api, user: Uuid, detail: &AttemptDetail) -> Vec<String> {
    let reply = api.get_as(user, &url(detail)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["keywords"]
        .as_array()
        .unwrap()
        .iter()
        .map(|keyword| keyword["word"].as_str().unwrap().to_owned())
        .collect()
}

fn body(checks: &[(&str, bool)]) -> Value {
    let checks: Vec<Value> = checks
        .iter()
        .map(|(word, known)| json!({"word": word, "known": known}))
        .collect();
    json!({
        "op_id": Uuid::now_v7(),
        "user_answer": null,
        "replays": 1,
        "speed": 1.0,
        "keyword_checks": checks,
        "blank_reason": null,
        "guessed": false,
        "final_cause": "UNKNOWN_WORD",
        "duration_ms": 30_000,
    })
}

async fn save(api: &Api, user: Uuid, detail: &AttemptDetail, body: &Value, status: u16) {
    let key = Uuid::now_v7().to_string();
    let reply = api.post_as(user, &url(detail), body, Some(&key)).await;
    assert_eq!(reply.status, status, "{}", reply.text());
}

async fn headwords(api: &Api, user: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT headword FROM cards WHERE user_id = $1 AND deleted_at IS NULL ORDER BY headword",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f03_r18_words_the_learner_lacks_come_first() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let detail = graded(&api, user).await;
    assert_eq!(
        shown(&api, user, &detail).await,
        ["researchers", "measured", "rainfall"]
    );

    // Another learner's cards change nothing.
    word(&api, other, "researchers").await;
    word(&api, user, "Researchers").await;
    word(&api, user, "measured").await;
    assert_eq!(
        shown(&api, user, &detail).await,
        ["rainfall", "ancient", "monument"]
    );

    // With too few words left, the ones the learner holds fill the three places.
    for held in ["rainfall", "ancient", "monument", "beside"] {
        word(&api, user, held).await;
    }
    assert_eq!(
        shown(&api, user, &detail).await,
        ["researchers", "measured", "rainfall"]
    );
}

#[tokio::test]
async fn f07_r01_unknown_keywords_become_cards() {
    let api = api().await;
    let user = Uuid::now_v7();
    let detail = graded(&api, user).await;
    // A word that is not in the sentence, the answer itself and a short word are ignored.
    let first = body(&[("Monument", false), ("rainfall", false), ("glacier", false)]);
    save(&api, user, &detail, &first, 201).await;
    assert_eq!(headwords(&api, user).await, ["monument", "rainfall"]);
    let stored: Vec<(String, String, Option<i32>)> = sqlx::query_as(
        "SELECT x.sentence, c.origin, x.start_ms FROM card_contexts x \
         JOIN cards c ON c.id = x.card_id WHERE c.user_id = $1",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(stored.len(), 2);
    for row in stored {
        assert_eq!(row, (SENTENCE.to_owned(), "error".to_owned(), Some(2_000)));
    }

    sqlx::query("DELETE FROM cards WHERE user_id = $1")
        .bind(user)
        .execute(&api.db.pool)
        .await
        .unwrap();
    save(&api, user, &detail, &first, 200).await;
    assert_eq!(headwords(&api, user).await, Vec::<String>::new());

    let mut off = body(&[("monument", false)]);
    off["add_unknown_words"] = json!(false);
    save(&api, user, &detail, &off, 201).await;
    assert_eq!(headwords(&api, user).await, Vec::<String>::new());

    let known = body(&[("monument", true), ("yesterday", false), ("the", false)]);
    save(&api, user, &detail, &known, 201).await;
    assert_eq!(headwords(&api, user).await, Vec::<String>::new());

    // A word outside the three shown still counts, and a card the learner has takes the
    // sentence instead of being made again.
    let held = word(&api, user, "beside").await;
    let mut again = body(&[("beside", false), ("ancient", false)]);
    again["add_unknown_words"] = json!(true);
    save(&api, user, &detail, &again, 201).await;
    assert_eq!(headwords(&api, user).await, ["ancient", "beside"]);
    let sentences: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM card_contexts WHERE card_id = $1::uuid AND sentence = $2",
    )
    .bind(held["id"].as_str().unwrap())
    .bind(SENTENCE)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(sentences, 1);

    let mut invalid = body(&[]);
    invalid["add_unknown_words"] = json!("yes");
    save(&api, user, &detail, &invalid, 422).await;
}
