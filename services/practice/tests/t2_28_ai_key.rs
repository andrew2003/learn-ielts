//! A grade made with a key that an AI proposed and nobody reviewed is flagged, and it makes no
//! entry in the error log until the key is reviewed.

#![cfg(test)]

mod support;

use serde_json::{Value, json};
use support::{Api, Caller, op};

fn set_source(answers: &mut Value, numbers: &[i64], source: &str) {
    for item in answers["items"].as_array_mut().unwrap() {
        if numbers.contains(&item["number"].as_i64().unwrap()) {
            item["source"] = json!(source);
        }
    }
}

async fn graded_with(source_of_first_two: &str) -> (Api, support::Exam, Value, Value, Vec<String>) {
    let api = Api::new().await;
    let source = source_of_first_two.to_owned();
    let exam = api
        .started_custom(
            Caller::new(),
            |_| {},
            move |answers| {
                set_source(answers, &[1, 2], &source);
            },
        )
        .await;
    let ops = vec![
        op(&exam.questions[0], 1, json!("wrong"), api.now()),
        api.right(&exam, 2, 1),
        op(&exam.questions[2], 1, json!("wrong"), api.now()),
    ];
    let reply = api.submit(&exam, "user", &ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let (items, flags): (Value, Vec<String>) =
        sqlx::query_as("SELECT items, flags FROM attempt_grades WHERE attempt_id = $1")
            .bind(exam.uuid())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    let (raw, payload): (i32, Value) = sqlx::query_as(
        "SELECT (payload->>'raw')::int, payload FROM outbox_events \
         WHERE subject = 'practice.attempt.graded.v1'",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(raw, 1);
    (api, exam, items, payload, flags)
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r05_ai_key_does_not_make_error_entries() {
    let (_api, exam, items, payload, flags) = graded_with("ai").await;
    assert!(
        flags.iter().any(|flag| flag == "AI_ANSWER_KEY"),
        "{flags:?}"
    );
    assert!(
        payload["flags"]
            .as_array()
            .unwrap()
            .contains(&json!("AI_ANSWER_KEY"))
    );
    let wrong: Vec<String> = payload["wrong_question_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    assert!(
        !wrong.contains(&exam.questions[0]),
        "an AI key made an error entry"
    );
    assert!(wrong.contains(&exam.questions[2]));
    assert_eq!(wrong.len(), 38);
    let first = &items[0];
    assert_eq!(first["correct"], false);
    assert_eq!(first["answer_source"], "ai");
    assert_eq!(items[1]["answer_source"], "ai");
    assert_eq!(items[2]["answer_source"], "original");
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r05_a_reviewed_key_makes_the_error_entry() {
    let (_api, exam, items, payload, flags) = graded_with("user").await;
    assert!(!flags.iter().any(|flag| flag == "AI_ANSWER_KEY"));
    let wrong = payload["wrong_question_ids"].as_array().unwrap();
    assert!(wrong.contains(&json!(exam.questions[0])));
    assert_eq!(wrong.len(), 39);
    assert_eq!(items[0]["answer_source"], "user");
}
