//! Part 2 of the grammar sessions: grading by rule, own sentences commented by AI, and the
//! dispute (F08-R01, F08-R07, F08-R08, F08-R10).

#![cfg(test)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Json, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use common::auth::InternalKey;
use common::events::SystemClock;
use learning::ai_media::fake::FeedbackBehaviour;
use learning::ai_media::http::HttpAiMedia;
use learning::ai_media::{AiMedia, AiMediaError, FeedbackState, GrammarFeedbackJob};
use learning::grammar::feedback::Output;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::grammar_files::{self as files, Content};
use crate::support::grammar_sessions::{
    EIGHT_AND_FOUR, OTHER, TOPIC, answer, answer_right, answer_with, begin, eight, exercises,
    finish_all, get, key, publish, right, start_topic, stored, wrong,
};
use crate::support::{Api, Reply};

const ANSWERS: &str = "/api/v1/grammar/answers";

fn field_error(reply: &Reply, field: &str, code: &str) {
    assert_eq!(reply.status, 422, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["code"], "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["field"], field, "{body}");
    assert_eq!(body["errors"][0]["code"], code, "{body}");
}

async fn error_code_of(api: &Api, exercise_id: &str) -> String {
    sqlx::query_scalar("SELECT error_code FROM grammar_exercises WHERE exercise_id = $1")
        .bind(Uuid::parse_str(exercise_id).unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn answers_stored(api: &Api, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM grammar_answers WHERE user_id = $1")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

fn own_exercises(session: &Value) -> Vec<String> {
    exercises(session)
        .into_iter()
        .filter(|(_, kind)| kind == "own_sentence")
        .map(|(id, _)| id)
        .collect()
}

fn issue(quote: &str, code: &str) -> Value {
    json!({
        "quote": quote,
        "error_code": code,
        "correction": "I have a cat.",
        "explanation": {"vi": "Can mao tu.", "en": "A noun needs an article."},
    })
}

fn done(issues: Vec<Value>) -> FeedbackBehaviour {
    FeedbackBehaviour::Done(Output {
        needs_check: false,
        issues,
    })
}

/// Sends an own sentence; the `202` answer.
async fn say(api: &Api, user: Uuid, session: &Value, text: &str) -> Value {
    let exercise = own_exercises(session)[0].clone();
    let reply = answer(api, user, session, &exercise, &json!(text)).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    reply.json()
}

fn answer_in<'a>(session: &'a Value, answer_id: &str) -> &'a Value {
    session["answers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|answer| answer["answer_id"] == answer_id)
        .unwrap()
}

#[tokio::test]
async fn f08_r08_each_kind_is_graded_by_rule() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let mut kinds = std::collections::BTreeSet::new();
    for (exercise_id, kind) in exercises(&session) {
        if kind == "own_sentence" {
            continue;
        }
        let (_, content) = stored(&api, &exercise_id).await;
        let code = error_code_of(&api, &exercise_id).await;
        let good = right(&api, &exercise_id).await;
        let reply = answer(&api, user, &session, &exercise_id, &good).await;
        assert_eq!(reply.status, 200, "{kind}: {}", reply.text());
        let body = reply.json();
        assert_eq!(body["correct"], true, "{kind}");
        assert_eq!(body["accepted"], content["accepted"], "{kind}");
        assert_eq!(body["explanation"], content["explanation"], "{kind}");
        assert_eq!(body["error_code"], code.as_str(), "{kind}");
        assert_eq!(body["value"], good, "{kind}");
        assert_eq!(body["feedback"], Value::Null);
        assert_eq!(body["disputed"], false);

        let bad = answer(&api, user, &session, &exercise_id, &wrong(&kind)).await;
        assert_eq!(bad.status, 200, "{kind}");
        let body = bad.json();
        assert_eq!(body["correct"], false, "{kind}");
        assert_eq!(body["accepted"], content["accepted"], "{kind}");
        assert_eq!(body["error_code"], code.as_str(), "{kind}");
        kinds.insert(kind);
    }
    assert_eq!(kinds.len(), 7);
}

#[tokio::test]
async fn f08_r08_several_correct_variants_all_pass() {
    let api = Api::new().await;
    let content = Content::standard(&[TOPIC]);
    content.edit(&format!("topics/{TOPIC}.json"), |lesson| {
        lesson["exercises"] = files::exercises(TOPIC, &EIGHT_AND_FOUR);
        let items = lesson["exercises"].as_array_mut().unwrap();
        items[1]["accepted"] = json!(["has", "owns", "possesses"]);
        items[6]["accepted"] = json!(["I'm happy.", "It isn't far.", "Yes, I can.", "I'd go."]);
        items[4]["accepted"] = json!([
            "The water in this river is cold.",
            "In this river the water is cold."
        ]);
    });
    publish(&api, &content, &[TOPIC], 1).await;
    crate::support::grammar_sessions::hold(&api, TOPIC, &[9, 10, 11, 12]).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let by_kind = |wanted: &str| {
        exercises(&session)
            .into_iter()
            .find(|(_, kind)| kind == wanted)
            .unwrap()
            .0
    };
    let fill = by_kind("fill_blank");
    let rewrite = by_kind("rewrite");
    let reorder = by_kind("reorder");

    let verdict = |reply: Reply| {
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()["correct"].as_bool().unwrap()
    };
    for variant in ["has", "owns", "possesses", "HAS", " owns "] {
        assert!(
            verdict(answer(&api, user, &session, &fill, &json!(variant)).await),
            "{variant}"
        );
    }
    assert!(!verdict(
        answer(&api, user, &session, &fill, &json!("have")).await
    ));
    for variant in [
        "I'm happy.",
        "I am happy",
        "i\u{2019}m  HAPPY!",
        "It is not far.",
        "it isn't   far",
        "Yes, I can.",
        "yes, i can",
        "I'd go",
    ] {
        assert!(
            verdict(answer(&api, user, &session, &rewrite, &json!(variant)).await),
            "{variant}"
        );
    }
    for variant in ["Yes I can.", "Yes; I can.", "I would go", "I am happy.."] {
        assert!(
            !verdict(answer(&api, user, &session, &rewrite, &json!(variant)).await),
            "{variant}"
        );
    }

    let pieces = |items: &[&str]| json!(items);
    for order in [
        pieces(&["the water", "in this river", "is", "cold"]),
        pieces(&["in this river", "the water", "is", "cold"]),
        json!("The water in this river is cold"),
    ] {
        assert!(
            verdict(answer(&api, user, &session, &reorder, &order).await),
            "{order}"
        );
    }
    for order in [
        pieces(&["the water", "in this river", "is"]),
        pieces(&["the water", "the water", "is", "cold"]),
        pieces(&["the water", "in this river", "is", "hot"]),
        pieces(&["is", "the water", "in this river", "cold"]),
        pieces(&["the water", "in this river", "is", "cold", "cold"]),
    ] {
        assert!(
            !verdict(answer(&api, user, &session, &reorder, &order).await),
            "{order}"
        );
    }
}

#[tokio::test]
async fn f08_r08_bad_values_are_422_with_the_field() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let by_kind = |wanted: &str| {
        exercises(&session)
            .into_iter()
            .find(|(_, kind)| kind == wanted)
            .unwrap()
            .0
    };
    let fill = by_kind("fill_blank");
    let reorder = by_kind("reorder");
    let own = own_exercises(&session)[0].clone();

    for (exercise, value, code) in [
        (&fill, json!(["has"]), "INVALID"),
        (&fill, json!(""), "EMPTY"),
        (&fill, json!("   "), "EMPTY"),
        (&fill, json!("x".repeat(1001)), "TOO_LONG"),
        (&fill, json!(7), "INVALID"),
        (&reorder, json!(vec!["p"; 31]), "TOO_LONG"),
        (&reorder, json!(["x".repeat(201)]), "TOO_LONG"),
        (&reorder, json!([]), "EMPTY"),
        (&reorder, json!([1, 2]), "INVALID"),
        (&own, json!("x".repeat(501)), "TOO_LONG"),
        (&own, json!(["a"]), "INVALID"),
        (&own, json!("  "), "EMPTY"),
    ] {
        let reply = answer(&api, user, &session, exercise, &value).await;
        if value.is_number() {
            assert_eq!(reply.status, 422, "{}", reply.text());
        } else {
            field_error(&reply, "value", code);
        }
    }
    let missing = api
        .post_as(
            user,
            &format!(
                "{}/answers",
                crate::support::grammar_sessions::path(&session)
            ),
            &json!({"op_id": Uuid::now_v7(), "exercise_id": fill}),
            Some(&key()),
        )
        .await;
    field_error(&missing, "value", "REQUIRED");
    assert_eq!(answers_stored(&api, user).await, 0);

    let limit = answer(&api, user, &session, &own, &json!("x".repeat(500))).await;
    assert_eq!(limit.status, 202);
}

#[tokio::test]
async fn f08_r01_exercise_not_in_the_session_is_422() {
    let api = Api::new().await;
    let content = Content::standard(&[TOPIC, OTHER]);
    publish(&api, &content, &[TOPIC, OTHER], 1).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let inside: Vec<String> = exercises(&session).into_iter().map(|(id, _)| id).collect();
    let outside: String = sqlx::query_scalar(
        "SELECT exercise_id::text FROM grammar_exercises \
         WHERE topic_code = $1 AND kind <> 'own_sentence' AND exercise_id::text <> ALL($2) LIMIT 1",
    )
    .bind(TOPIC)
    .bind(&inside)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    let elsewhere: String = sqlx::query_scalar(
        "SELECT exercise_id::text FROM grammar_exercises WHERE topic_code = $1 LIMIT 1",
    )
    .bind(OTHER)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    for exercise in [outside, elsewhere, Uuid::now_v7().to_string()] {
        let reply = answer(&api, user, &session, &exercise, &json!("goes")).await;
        field_error(&reply, "exercise_id", "NOT_IN_SESSION");
    }
    assert_eq!(answers_stored(&api, user).await, 0);
}

#[tokio::test]
async fn f08_r01_same_op_id_answers_the_stored_answer() {
    let api = Api::new().await;
    let content = Content::standard(&[TOPIC, OTHER]);
    publish(&api, &content, &[TOPIC, OTHER], 1).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let (exercise, kind) = exercises(&session)[0].clone();
    let op = Uuid::now_v7();

    let first = answer_with(&api, user, &session, op, &exercise, &wrong(&kind)).await;
    assert_eq!(first.status, 200);
    let good = right(&api, &exercise).await;
    let again = answer_with(&api, user, &session, op, &exercise, &good).await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json(), first.json());
    assert_eq!(again.json()["correct"], false);
    assert_eq!(answers_stored(&api, user).await, 1);

    let other = begin_topic(&api, user, OTHER).await;
    let (other_exercise, _) = exercises(&other)[0].clone();
    let clash = answer_with(&api, user, &other, op, &other_exercise, &json!("x")).await;
    field_error(&clash, "op_id", "INVALID");
    assert_eq!(answers_stored(&api, user).await, 1);

    let own = own_exercises(&session)[0].clone();
    let own_op = Uuid::now_v7();
    let pending = answer_with(&api, user, &session, own_op, &own, &json!("I have a cat.")).await;
    assert_eq!(pending.status, 202);
    assert_eq!(pending.json()["feedback"]["state"], "pending");
    api.ai_media
        .behave_feedback(done(vec![issue("have a cat", "ART-01")]));
    let current = get(&api, user, &session).await.json();
    let id = pending.json()["answer_id"].as_str().unwrap().to_owned();
    assert_eq!(answer_in(&current, &id)["feedback"]["state"], "done");
    let replay = answer_with(&api, user, &session, own_op, &own, &json!("other words")).await;
    assert_eq!(replay.status, 202);
    assert_eq!(replay.json()["answer_id"], id.as_str());
    assert_eq!(replay.json()["feedback"]["state"], "done");
    assert_eq!(replay.json()["value"], "I have a cat.");
}

async fn begin_topic(api: &Api, user: Uuid, topic: &str) -> Value {
    let reply = start_topic(api, user, topic, "lesson").await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f08_r01_only_the_first_answer_counts() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let (first_exercise, kind) = exercises(&session)[0].clone();
    let wrong_one = answer(&api, user, &session, &first_exercise, &wrong(&kind)).await;
    assert_eq!(wrong_one.json()["correct"], false);
    let right_one = answer_right(&api, user, &session, &first_exercise).await;
    assert_eq!(right_one["correct"], true);
    let counted: Vec<bool> = sqlx::query_scalar(
        "SELECT counted FROM grammar_answers WHERE session_id = $1 AND exercise_id = $2 \
         ORDER BY created_at, answer_id",
    )
    .bind(Uuid::parse_str(session["session_id"].as_str().unwrap()).unwrap())
    .bind(Uuid::parse_str(&first_exercise).unwrap())
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(counted, [true, false]);

    let (second_exercise, _) = exercises(&session)[1].clone();
    let value = right(&api, &second_exercise).await;
    let (one, two) = tokio::join!(
        answer(&api, user, &session, &second_exercise, &value),
        answer(&api, user, &session, &second_exercise, &value)
    );
    assert_eq!((one.status, two.status), (200, 200));
    let counted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grammar_answers WHERE exercise_id = $1 AND counted",
    )
    .bind(Uuid::parse_str(&second_exercise).unwrap())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(counted, 1);
    let all: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_answers WHERE exercise_id = $1")
            .bind(Uuid::parse_str(&second_exercise).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(all, 2);

    crate::support::grammar_sessions::walk_to_wrap_up(&api, user, &session).await;
    let finished = crate::support::grammar_sessions::finish(&api, user, &session).await;
    assert_eq!(finished.status, 200, "{}", finished.text());
    let summary = finished.json()["summary"].clone();
    assert_eq!(summary["answered"], 2);
    assert_eq!(summary["correct"], 1);
}

#[tokio::test]
async fn f08_r01_answer_after_finish_is_409() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let (exercise, _) = exercises(&session)[0].clone();
    let value = right(&api, &exercise).await;
    let op = Uuid::now_v7();
    let first = answer_with(&api, user, &session, op, &exercise, &value).await;
    assert_eq!(first.status, 200);
    finish_all(&api, user, &session).await;

    let late = answer(&api, user, &session, &exercise, &value).await;
    assert_eq!(late.status, 409);
    assert_eq!(late.code(), "SESSION_FINISHED");
    let replay = answer_with(&api, user, &session, op, &exercise, &value).await;
    assert_eq!(replay.status, 200);
    assert_eq!(replay.json(), first.json());
    assert_eq!(answers_stored(&api, user).await, 1);
}

#[tokio::test]
async fn f08_r07_own_sentence_is_202_pending_then_done() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let accepted = say(&api, user, &session, "  I have cat in my room.  ").await;
    let id = accepted["answer_id"].as_str().unwrap().to_owned();
    assert_eq!(accepted["correct"], Value::Null);
    assert_eq!(accepted["accepted"], json!([]));
    assert_eq!(accepted["explanation"], Value::Null);
    assert_eq!(accepted["error_code"], Value::Null);
    assert_eq!(accepted["value"], "I have cat in my room.");
    assert_eq!(
        accepted["feedback"],
        json!({"state": "pending", "needs_check": false, "issues": [], "ai": true})
    );
    assert_eq!(accepted["disputed"], false);

    let jobs = api.ai_media.feedback_jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].user_id, user);
    assert_eq!(jobs[0].answer_id.to_string(), id);
    assert_eq!(jobs[0].topic_code, TOPIC);
    assert_eq!(jobs[0].error_codes, ["SVA-01"]);
    assert_eq!(jobs[0].task_en, "Write");
    assert_eq!(jobs[0].sentence, "I have cat in my room.");

    let waiting = get(&api, user, &session).await.json();
    assert_eq!(answer_in(&waiting, &id)["feedback"]["state"], "pending");
    assert_eq!(api.ai_media.feedback_jobs().len(), 1);

    api.ai_media
        .behave_feedback(done(vec![issue("have cat", "ART-01")]));
    let ready = get(&api, user, &session).await.json();
    let comment = &answer_in(&ready, &id)["feedback"];
    assert_eq!(comment["state"], "done");
    assert_eq!(comment["ai"], true);
    assert_eq!(comment["needs_check"], false);
    assert_eq!(comment["issues"][0]["quote"], "have cat");
    assert_eq!(comment["issues"][0]["error_code"], "ART-01");
    assert_eq!(
        comment["issues"][0]["explanation"]["en"],
        "A noun needs an article."
    );
    assert_eq!(api.ai_media.feedback_jobs().len(), 1);

    assert!(
        crate::support::grammar_sessions::standing(&api, user)
            .await
            .is_none()
    );
    finish_all(&api, user, &session).await;
    let summary = get(&api, user, &session).await.json()["summary"].clone();
    assert_eq!(summary["answered"], 0);
    assert_eq!(summary["correct"], 0);
    let counted: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_answers WHERE user_id = $1 AND counted")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(counted, 0);
}

fn comment_of(session: &Value, answer_id: &str) -> Value {
    answer_in(session, answer_id)["feedback"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f08_r07_ai_output_is_checked_again() {
    let api = Api::new().await;
    eight(&api).await;

    // A quote that is not in the sentence is dropped and the comment says to check.
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.ai_media.behave_feedback(done(vec![
        issue("has dog", "ART-01"),
        issue("have cat", "ART-01"),
    ]));
    let comment = comment_of(&get(&api, user, &session).await.json(), &id);
    assert_eq!(comment["state"], "done");
    assert_eq!(comment["needs_check"], true);
    assert_eq!(comment["issues"].as_array().unwrap().len(), 1);
    assert_eq!(comment["issues"][0]["quote"], "have cat");

    // Six issues: five are kept.
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "alpha beta gamma delta epsilon zeta").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.ai_media.behave_feedback(done(
        ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"]
            .iter()
            .map(|word| issue(word, "ART-01"))
            .collect(),
    ));
    let comment = comment_of(&get(&api, user, &session).await.json(), &id);
    assert_eq!(comment["issues"].as_array().unwrap().len(), 5);

    // An unknown label gets the fallback code; a long correction drops the issue.
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut long = issue("in my room", "ART-01");
    long["correction"] = json!("x".repeat(600));
    api.ai_media
        .behave_feedback(done(vec![issue("have cat", "NOT A CODE"), long]));
    let comment = comment_of(&get(&api, user, &session).await.json(), &id);
    assert_eq!(comment["issues"].as_array().unwrap().len(), 1);
    assert_eq!(comment["issues"][0]["error_code"], "OTH-00");
    assert_eq!(comment["needs_check"], true);

    // A job that finished with nothing usable is failed.
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.ai_media.behave_feedback(FeedbackBehaviour::Empty);
    let comment = comment_of(&get(&api, user, &session).await.json(), &id);
    assert_eq!(
        comment,
        json!({"state": "failed", "needs_check": false, "issues": [], "ai": true})
    );
    api.ai_media
        .behave_feedback(done(vec![issue("have cat", "ART-01")]));
    let late = comment_of(&get(&api, user, &session).await.json(), &id);
    assert_eq!(late["state"], "failed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f08_r07_a_slow_or_absent_ai_media_is_waited_for_then_given_up() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    api.ai_media
        .behave_feedback(FeedbackBehaviour::Create(AiMediaError::Unavailable));
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(api.ai_media.feedback_jobs().is_empty());
    let still = get(&api, user, &session).await.json();
    assert_eq!(comment_of(&still, &id)["state"], "pending");
    assert!(api.ai_media.feedback_jobs().is_empty());

    // Two reads at once make one job.
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let (one, two) = tokio::join!(get(&api, user, &session), get(&api, user, &session));
    assert_eq!((one.status, two.status), (200, 200));
    assert_eq!(api.ai_media.feedback_jobs().len(), 1);
    let stored_job: Option<Uuid> =
        sqlx::query_scalar("SELECT feedback_job_id FROM grammar_answers WHERE answer_id = $1")
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert!(stored_job.is_some());

    // Waiting for 120 seconds gives up.
    let other = Uuid::now_v7();
    let second = begin(&api, other, "lesson").await;
    api.ai_media
        .behave_feedback(FeedbackBehaviour::Create(AiMediaError::Unavailable));
    let late = say(&api, other, &second, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.clock.advance(100);
    assert_eq!(
        comment_of(&get(&api, other, &second).await.json(), &late)["state"],
        "pending"
    );
    api.clock.advance(30);
    assert_eq!(
        comment_of(&get(&api, other, &second).await.json(), &late)["state"],
        "failed"
    );
    api.ai_media
        .behave_feedback(done(vec![issue("have cat", "ART-01")]));
    assert_eq!(
        comment_of(&get(&api, other, &second).await.json(), &late)["state"],
        "failed"
    );
}

#[tokio::test]
async fn f08_r07_a_finished_comment_is_kept_after_the_wait() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(api.ai_media.feedback_jobs().len(), 1);

    // The job ended long ago; the learner comes back after 200 seconds.
    api.ai_media
        .behave_feedback(done(vec![issue("have cat", "ART-01")]));
    api.clock.advance(200);
    let back = get(&api, user, &session).await.json();
    let comment = comment_of(&back, &id);
    assert_eq!(comment["state"], "done", "{comment}");
    assert_eq!(comment["issues"][0]["quote"], "have cat");

    // A job that is still pending after 120 seconds is given up.
    let other = Uuid::now_v7();
    let second = begin(&api, other, "lesson").await;
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let slow = say(&api, other, &second, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.clock.advance(100);
    assert_eq!(
        comment_of(&get(&api, other, &second).await.json(), &slow)["state"],
        "pending"
    );
    api.clock.advance(30);
    assert_eq!(
        comment_of(&get(&api, other, &second).await.json(), &slow)["state"],
        "failed"
    );

    // A read error after 120 seconds gives up too.
    let third_user = Uuid::now_v7();
    let third = begin(&api, third_user, "lesson").await;
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let broken = say(&api, third_user, &third, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.ai_media
        .behave_feedback(FeedbackBehaviour::Result(AiMediaError::Unavailable));
    api.clock.advance(130);
    assert_eq!(
        comment_of(&get(&api, third_user, &third).await.json(), &broken)["state"],
        "failed"
    );
}

#[tokio::test]
async fn f08_r07_no_database_connection_waits_for_ai_media() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(api.ai_media.feedback_jobs().len(), 1);

    // `ai-media` stops answering; a read of the session waits for it.
    api.ai_media.hold_feedback();
    let lesson = format!("/api/v1/grammar/topics/{TOPIC}/lesson");
    let other = Uuid::now_v7();
    let (waited, (in_use, meanwhile)) = tokio::join!(get(&api, user, &session), async {
        let entered = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while api.ai_media.feedback_waiting() == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(entered.is_ok(), "the read never reached ai-media");
        let pool = &api.state.pool;
        let in_use = pool.size() - u32::try_from(pool.num_idle()).unwrap();
        let meanwhile = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            api.get_as(other, &lesson),
        )
        .await;
        api.ai_media.release_feedback();
        (in_use, meanwhile)
    });
    assert_eq!(
        in_use, 0,
        "a connection was held while ai-media was waited for"
    );
    assert_eq!(meanwhile.expect("another request had to wait").status, 200);
    assert_eq!(waited.status, 200);
    assert_eq!(comment_of(&waited.json(), &id)["state"], "pending");
}

#[tokio::test]
async fn f08_r10_dispute_and_withdraw() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let id = say(&api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = format!("{ANSWERS}/{id}/dispute");

    // A comment that is still pending cannot be disputed.
    let early = api.post_as(user, &url, &json!({}), Some(&key())).await;
    assert_eq!(early.status, 409);
    assert_eq!(early.code(), "NO_FEEDBACK");

    api.ai_media
        .behave_feedback(done(vec![issue("have cat", "ART-01")]));
    let ready = get(&api, user, &session).await.json();
    assert_eq!(answer_in(&ready, &id)["disputed"], false);

    let disputed = api.post_as(user, &url, &json!({}), Some(&key())).await;
    assert_eq!(disputed.status, 204);
    assert!(disputed.bytes.is_empty());
    let stamp: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT disputed_at FROM grammar_answers WHERE answer_id = $1")
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert!(stamp.is_some());
    assert_eq!(
        answer_in(&get(&api, user, &session).await.json(), &id)["disputed"],
        true
    );
    api.clock.advance(60);
    assert_eq!(
        api.post_as(user, &url, &json!({}), Some(&key()))
            .await
            .status,
        204
    );
    let again: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT disputed_at FROM grammar_answers WHERE answer_id = $1")
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(again, stamp);

    let withdrawn = api.delete_as(user, &url, Some(&key())).await;
    assert_eq!(withdrawn.status, 204);
    assert_eq!(
        answer_in(&get(&api, user, &session).await.json(), &id)["disputed"],
        false
    );
    assert_eq!(api.delete_as(user, &url, Some(&key())).await.status, 204);
    assert_eq!(api.post_as(user, &url, &json!({}), None).await.status, 400);

    // Not the caller's, not an answer, not a graded one.
    let stranger = Uuid::now_v7();
    assert_eq!(
        api.post_as(stranger, &url, &json!({}), Some(&key()))
            .await
            .status,
        404
    );
    assert_eq!(
        api.delete_as(stranger, &url, Some(&key())).await.status,
        404
    );
    let bad = format!("{ANSWERS}/not-a-uuid/dispute");
    assert_eq!(
        api.post_as(user, &bad, &json!({}), Some(&key()))
            .await
            .status,
        404
    );
    let (exercise, _) = exercises(&session)[0].clone();
    let graded = answer_right(&api, user, &session, &exercise).await;
    let graded_url = format!(
        "{ANSWERS}/{}/dispute",
        graded["answer_id"].as_str().unwrap()
    );
    let refused = api
        .post_as(user, &graded_url, &json!({}), Some(&key()))
        .await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.code(), "NO_FEEDBACK");

    // A comment that failed cannot be disputed either.
    let failing = begin_failed(&api).await;
    let refused = api
        .post_as(failing.0, &failing.1, &json!({}), Some(&key()))
        .await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.code(), "NO_FEEDBACK");
}

async fn begin_failed(api: &Api) -> (Uuid, String) {
    let user = Uuid::now_v7();
    let session = begin(api, user, "lesson").await;
    api.ai_media.behave_feedback(FeedbackBehaviour::Pending);
    let id = say(api, user, &session, "I have cat in my room.").await["answer_id"]
        .as_str()
        .unwrap()
        .to_owned();
    api.ai_media.behave_feedback(FeedbackBehaviour::Failed);
    let seen = get(api, user, &session).await.json();
    assert_eq!(comment_of(&seen, &id)["state"], "failed");
    (user, format!("{ANSWERS}/{id}/dispute"))
}

type Seen = Arc<Mutex<Vec<(String, Option<String>, Value)>>>;

#[derive(Clone)]
struct Script {
    seen: Seen,
    status: u16,
    body: Value,
}

async fn scripted(
    State(script): State<Script>,
    uri: Uri,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let key = headers
        .get("Idempotency-Key")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = body.map(|Json(body)| body).unwrap_or(Value::Null);
    script
        .seen
        .lock()
        .unwrap()
        .push((uri.path().to_owned(), key, body));
    let status = StatusCode::from_u16(script.status).unwrap();
    (status, axum::Json(script.body.clone())).into_response()
}

async fn serve(status: u16, body: Value) -> (HttpAiMedia, Seen) {
    let script = Script {
        seen: Seen::default(),
        status,
        body,
    };
    let seen = script.seen.clone();
    let router = Router::new().fallback(scripted).with_state(script);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client =
        HttpAiMedia::new(&base, InternalKey::development(), Arc::new(SystemClock)).unwrap();
    (client, seen)
}

#[tokio::test]
async fn f08_r07_the_feedback_job_is_sent_and_read_in_the_shape_of_the_contract() {
    let (job_id, answer_id, user) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let job = GrammarFeedbackJob {
        user_id: user,
        answer_id,
        topic_code: "GR-2-04".to_owned(),
        error_codes: vec!["ART-01".to_owned()],
        task_en: "Write two sentences.".to_owned(),
        sentence: "I have cat.".to_owned(),
    };
    let (client, seen) = serve(202, json!({"job_id": job_id, "state": "queued"})).await;
    assert_eq!(client.create_grammar_feedback(&job).await, Ok(job_id));
    let (path, key, body) = seen.lock().unwrap()[0].clone();
    assert_eq!(path, "/internal/v1/jobs");
    assert_eq!(key, Some(answer_id.to_string()));
    assert_eq!(
        body,
        json!({"kind": "grammar.feedback", "priority": "now",
            "dedupe_key": format!("grammar-feedback:{answer_id}"),
            "resource": {"type": "grammar_answer", "id": answer_id}, "user_id": user,
            "input": {"topic_code": "GR-2-04", "error_codes": ["ART-01"],
                "task_en": "Write two sentences.", "sentence": "I have cat."}})
    );

    let output = json!({"output": {"state_ok": false, "needs_check": true, "ai": true,
        "dropped": [], "issues": [issue("have cat", "ART-01")]}});
    let (client, _) = serve(200, output).await;
    let FeedbackState::Done(Some(read)) = client.grammar_feedback_result(job_id).await.unwrap()
    else {
        panic!("not done");
    };
    assert!(read.needs_check);
    assert_eq!(read.issues, [issue("have cat", "ART-01")]);

    let (client, _) = serve(200, json!({"output": null})).await;
    assert_eq!(
        client.grammar_feedback_result(job_id).await,
        Ok(FeedbackState::Done(None))
    );
    let (client, _) = serve(409, json!({"state": "running"})).await;
    assert_eq!(
        client.grammar_feedback_result(job_id).await,
        Ok(FeedbackState::Pending)
    );
    let (client, _) = serve(409, json!({"state": "failed"})).await;
    assert_eq!(
        client.grammar_feedback_result(job_id).await,
        Ok(FeedbackState::Failed)
    );
    let (client, _) = serve(503, json!({})).await;
    assert_eq!(
        client.grammar_feedback_result(job_id).await,
        Err(AiMediaError::Unavailable)
    );
}
