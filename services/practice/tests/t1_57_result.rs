//! The result of a submitted attempt: answers, keys, evidence, flags, highlighted words.

#![cfg(test)]

mod support;

use std::sync::Arc;

use practice::clock::sweeper;
use practice::content::ContentError;
use serde_json::{Value, json};
use support::{Api, Caller, Exam};
use uuid::Uuid;

fn right_answers(api: &Api, exam: &Exam, count: usize) -> Vec<Value> {
    (1..=count).map(|n| api.right(exam, n, 1)).collect()
}

fn question(body: &Value, number: i64) -> &Value {
    body["questions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|question| question["number"] == number)
        .unwrap()
}

fn evidence_for(items: &mut Value, numbers: &[i64]) {
    for item in items["items"].as_array_mut().unwrap() {
        let number = item["number"].as_i64().unwrap();
        if numbers.contains(&number) {
            item["evidence"] = json!({
                "text": format!("Sentence {number}."),
                "start_ms": number * 1000,
                "end_ms": number * 1000 + 500,
            });
        }
    }
}

async fn graded_exam(api: &Api, right: usize) -> Exam {
    let exam = api.started_exam(Caller::new()).await;
    let reply = api
        .submit(&exam, "user", &right_answers(api, &exam, right))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    exam
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_result_before_submit_is_409() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.new_exam(caller).await;
    let mut seen = Vec::new();
    for (kind, seq) in [
        (None, 0),
        (Some("sound_check_passed"), 1),
        (Some("audio_ready"), 2),
        (Some("exam_started"), 3),
        (Some("audio_ended"), 4),
    ] {
        if let Some(kind) = kind {
            assert_eq!(api.event(&exam, kind, seq).await.status, 200);
        }
        let reply = api.result(&exam).await;
        assert_eq!(reply.status, 409, "{}", reply.text());
        assert_eq!(reply.code(), "NOT_SUBMITTED");
        assert_eq!(
            reply.header("cache-control").as_deref(),
            Some("private, no-store")
        );
        let body = reply.text();
        for word in ["questions", "accepted", "given", "evidence", "a1"] {
            assert!(!body.contains(&format!("\"{word}\"")), "{word}: {body}");
        }
        seen.push(reply.status);
    }
    assert_eq!(seen.len(), 5);
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 0);
    assert!(api.content.answers_asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_result_of_an_expired_unstarted_attempt_is_409() {
    let api = Api::new().await;
    let exam = api.new_exam(Caller::new()).await;
    api.clock.advance(180 * 60 + 1);
    sweeper::run_once(&api.state).await;
    let state: String = sqlx::query_scalar("SELECT state FROM attempts WHERE id = $1")
        .bind(exam.uuid())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(state, "expired");
    let reply = api.result(&exam).await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "NOT_SUBMITTED");
    assert_eq!(reply.json()["detail"], "This attempt has no result");
    assert_eq!(
        reply.header("cache-control").as_deref(),
        Some("private, no-store")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_result_has_all_40_questions_with_evidence() {
    let api = Api::new().await;
    let exam = api
        .started_custom(
            Caller::new(),
            |_| {},
            |answers| {
                evidence_for(answers, &(1..=30).collect::<Vec<_>>());
                answers["items"][4]["accepted"] = json!(["library"]);
            },
        )
        .await;
    let mut ops = right_answers(&api, &exam, 38);
    ops[4] = support::op(&exam.questions[4], 1, json!("libary"), api.now());
    ops[5] = support::op(&exam.questions[5], 1, Value::Null, api.now());
    let reply = api.submit(&exam, "user", &ops).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let result = api.result(&exam).await;
    assert_eq!(result.status, 200, "{}", result.text());
    assert_eq!(
        result.header("cache-control").as_deref(),
        Some("private, no-store")
    );
    let body = result.json();
    let numbers: Vec<i64> = body["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["number"].as_i64().unwrap())
        .collect();
    assert_eq!(numbers, (1..=40).collect::<Vec<_>>());
    assert_eq!(body["attempt_id"], exam.id);
    assert_eq!(body["state"], "graded");
    assert_eq!(
        (body["raw"].as_i64(), body["max"].as_i64()),
        (Some(36), Some(40))
    );
    assert_eq!(body["grade_version"], 1);
    assert!(body["band"].is_number());
    assert_eq!(body["band_estimate"], true);
    assert_eq!(body["band_table_version"], 1);
    assert!(body.get("band_note").is_none());
    assert_eq!(body["flags"], json!([]));
    let five = question(&body, 5);
    assert_eq!(five["correct"], false);
    assert_eq!(five["reason"], "SPELLING");
    assert_eq!(five["accepted"], json!(["library"]));
    assert_eq!(five["given"], "libary");
    let six = question(&body, 6);
    assert_eq!(six["given"], Value::Null);
    assert_eq!(six["reason"], "EMPTY");
    let one = question(&body, 1);
    assert_eq!(one["correct"], true);
    assert_eq!(
        one["evidence"],
        json!({"text": "Sentence 1.", "start_ms": 1000, "end_ms": 1500})
    );
    assert!(question(&body, 31).get("evidence").is_none());
    let with = body["questions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item.get("evidence").is_some())
        .count();
    assert_eq!(with, 30);
    assert!(body.get("highlighted_words").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_result_of_another_user_is_404() {
    let api = Api::new().await;
    let exam = graded_exam(&api, 5).await;
    let theirs = api.result_as(Caller::new(), &exam.id).await;
    let unknown = api
        .result_as(Caller::new(), &Uuid::now_v7().to_string())
        .await;
    assert_eq!(theirs.status, 404);
    assert_eq!(theirs.without_trace(), unknown.without_trace());
    assert!(!theirs.text().contains("questions"));
    let bad = api.result_as(exam.caller, "not-an-id").await;
    assert!(bad.status == 400 || bad.status == 404, "{}", bad.status);
    let anonymous = api
        .send(support::get(&format!(
            "/api/v1/attempts/{}/result",
            exam.id
        )))
        .await;
    assert_eq!(anonymous.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_result_twice_is_the_same() {
    let api = Api::new().await;
    let exam = graded_exam(&api, 12).await;
    let first = api.result(&exam).await;
    let second = api.result(&exam).await;
    assert_eq!((first.status, second.status), (200, 200));
    assert_eq!(first.json(), second.json());
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_result_does_not_need_the_lease() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let other = api.claim(exam.caller, &exam.id, "Safari").await;
    assert_eq!(other.status, 200, "{}", other.text());
    let second = Exam {
        token: other.json()["lease_token"].as_str().unwrap().to_owned(),
        ..exam.clone()
    };
    let done = api
        .submit(&second, "user", &right_answers(&api, &second, 3))
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    // The first device holds a token that is no longer the lease; it can still read.
    let reply = api.result(&exam).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["raw"], 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_submitted_but_content_down_is_503_then_200() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    let keys = support::answers_body(&exam.snapshot);
    api.content.answer_answers(Err(ContentError::Unavailable));
    let reply = api
        .submit(&exam, "user", &right_answers(&api, &exam, 20))
        .await;
    assert_eq!(reply.json()["state"], "submitted", "{}", reply.text());
    let waiting = api.result(&exam).await;
    assert_eq!(waiting.status, 503, "{}", waiting.text());
    assert_eq!(waiting.code(), "UNAVAILABLE");
    assert_eq!(waiting.header("retry-after").as_deref(), Some("5"));
    assert!(!waiting.text().contains("questions"));
    api.content.answer_answers(Ok(keys));
    let done = api.result(&exam).await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(done.json()["state"], "graded");
    assert_eq!(done.json()["raw"], 20);
    let graded = api
        .outbox_names()
        .await
        .iter()
        .filter(|name| name.as_str() == "practice.attempt.graded.v1")
        .count();
    assert_eq!(graded, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_two_reads_while_ungraded_grade_once() {
    let api = Arc::new(Api::new().await);
    let exam = api.started_exam(Caller::new()).await;
    let keys = support::answers_body(&exam.snapshot);
    api.content.answer_answers(Err(ContentError::Unavailable));
    api.submit(&exam, "user", &right_answers(&api, &exam, 8))
        .await;
    api.content.answer_answers(Ok(keys));
    let (a, b) = (api.clone(), api.clone());
    let (e1, e2) = (exam.clone(), exam.clone());
    let one = tokio::spawn(async move { a.result(&e1).await });
    let two = tokio::spawn(async move { b.result(&e2).await });
    let (one, two) = (one.await.unwrap(), two.await.unwrap());
    assert_eq!((one.status, two.status), (200, 200), "{}", one.text());
    assert_eq!(one.json(), two.json());
    assert_eq!(api.db.count("SELECT count(*) FROM attempt_grades").await, 1);
    let graded = api
        .outbox_names()
        .await
        .iter()
        .filter(|name| name.as_str() == "practice.attempt.graded.v1")
        .count();
    assert_eq!(graded, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r21_incomplete_test_has_no_band() {
    let api = Api::new().await;
    let exam = api
        .started_custom(
            Caller::new(),
            |_| {},
            |answers| {
                answers["items"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|item| item["number"] != 7);
            },
        )
        .await;
    api.submit(&exam, "user", &right_answers(&api, &exam, 30))
        .await;
    let body = api.result(&exam).await.json();
    assert!(
        body["flags"]
            .as_array()
            .unwrap()
            .contains(&json!("INCOMPLETE_TEST"))
    );
    assert!(body.get("band").is_none());
    assert!(body.get("band_estimate").is_none());
    assert!(body.get("band_table_version").is_none());
    assert_eq!(body["max"], 39);
    assert_eq!(question(&body, 7)["accepted"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r21_below_four_has_band_note() {
    let api = Api::new().await;
    let exam = graded_exam(&api, 10).await;
    let body = api.result(&exam).await.json();
    assert_eq!(body["raw"], 10);
    assert!(body.get("band").is_none());
    assert!(body.get("band_estimate").is_none());
    assert_eq!(body["band_note"], "BELOW_4");
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_flags_are_copied() {
    let api = Api::new().await;
    let exam = api.started_exam(Caller::new()).await;
    sqlx::query("UPDATE attempts SET flags = ARRAY['INTERRUPTED', 'TIMED_OUT'] WHERE id = $1")
        .bind(exam.uuid())
        .execute(&api.db.pool)
        .await
        .unwrap();
    api.submit(&exam, "user", &right_answers(&api, &exam, 25))
        .await;
    let body = api.result(&exam).await.json();
    assert_eq!(body["flags"], json!(["INTERRUPTED", "TIMED_OUT"]));
}

fn span(text: &str, needle: &str, nth: usize) -> (usize, usize) {
    let byte = text.match_indices(needle).nth(nth).unwrap().0;
    let start = text[..byte].chars().count();
    (start, start + needle.chars().count())
}

fn highlight(question: &str, start: usize, end: usize) -> Value {
    json!({
        "id": Uuid::now_v7(),
        "kind": "highlight",
        "question_id": question,
        "start": start,
        "end": end,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r08_highlighted_words() {
    let api = Api::new().await;
    let prompt =
        "B\u{1EA3}o t\u{E0}ng: curator, Curator and L\u{EA} V\u{103}n H\u{F9}ng said, curator.";
    let exam = api
        .started_custom(
            Caller::new(),
            |snapshot| {
                snapshot["questions"][0]["prompt"] = json!(prompt);
            },
            |_| {},
        )
        .await;
    let q1 = exam.questions[0].as_str();
    let q2 = exam.questions[1].as_str();
    let chars = prompt.chars().count();
    let said = span(prompt, "said,", 0);
    let first = span(prompt, "curator,", 0);
    let again = span(prompt, "Curator", 0);
    let phrase = span(prompt, "L\u{EA} V\u{103}n", 0);
    let hung = span(prompt, "H\u{F9}ng", 0);
    let items = json!([
        highlight(q2, 0, 8),
        highlight(q1, said.0, said.1),
        highlight(q1, again.0, again.1),
        highlight(q1, phrase.0, phrase.1),
        highlight(q1, first.0, first.1),
        highlight(q1, hung.0, hung.1),
        highlight(q1, chars - 2, chars + 5),
        highlight(q1, 500, 510),
        highlight(q1, 3, 3),
    ]);
    let saved = api
        .put_annotations(exam.caller, &exam.id, &exam.token, 0, &items)
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    api.submit(&exam, "user", &right_answers(&api, &exam, 2))
        .await;
    let body = api.result(&exam).await.json();
    assert_eq!(
        body["highlighted_words"],
        json!(["curator", "H\u{F9}ng", "said", "Question"])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r08_no_highlights_means_no_field() {
    let api = Api::new().await;
    let exam = graded_exam(&api, 4).await;
    let body = api.result(&exam).await.json();
    assert!(body.get("highlighted_words").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_old_grade_without_evidence_is_served() {
    let api = Api::new().await;
    let exam = api
        .started_custom(
            Caller::new(),
            |_| {},
            |answers| evidence_for(answers, &[1, 2, 3]),
        )
        .await;
    api.submit(&exam, "user", &right_answers(&api, &exam, 3))
        .await;
    sqlx::query(
        "UPDATE attempt_grades SET items = (SELECT jsonb_agg(item - 'evidence') \
         FROM jsonb_array_elements(items) AS item) WHERE attempt_id = $1",
    )
    .bind(exam.uuid())
    .execute(&api.db.pool)
    .await
    .unwrap();
    let reply = api.result(&exam).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(
        reply.json()["questions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item.get("evidence").is_none())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_evidence_with_odd_times_is_kept_as_text() {
    let api = Api::new().await;
    let exam = api
        .started_custom(
            Caller::new(),
            |_| {},
            |answers| {
                let items = answers["items"].as_array_mut().unwrap();
                items[0]["evidence"] = json!({"text": "Only text."});
                items[1]["evidence"] = json!({"text": "Backwards.", "start_ms": 9, "end_ms": 3});
                items[2]["evidence"] = json!({"text": "One time.", "start_ms": 9});
                items[3]["evidence"] = json!({"start_ms": 1, "end_ms": 2});
            },
        )
        .await;
    api.submit(&exam, "user", &right_answers(&api, &exam, 1))
        .await;
    let body = api.result(&exam).await.json();
    assert_eq!(
        question(&body, 1)["evidence"],
        json!({"text": "Only text."})
    );
    assert_eq!(
        question(&body, 2)["evidence"],
        json!({"text": "Backwards."})
    );
    assert_eq!(question(&body, 3)["evidence"], json!({"text": "One time."}));
    assert!(question(&body, 4).get("evidence").is_none());
}
