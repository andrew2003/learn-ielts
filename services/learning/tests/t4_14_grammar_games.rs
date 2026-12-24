//! Grammar games (F08-R09): a round of one kind of exercise that is graded and scored but never
//! changes what the learner is said to know.

#![cfg(test)]

use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::Api;
use crate::support::daily::today;
use crate::support::grammar_files::{self as files, Content};
use crate::support::grammar_sessions::{
    OTHER, TOPIC, answer, answer_right, answer_with, begin, count, course, exercises, finish,
    finish_all, get, key, patch, plain, publish, right, standing, start, start_topic, step, stored,
    wrong,
};

const FIX: &str = "game_fix_error";
const BUILD: &str = "game_reorder";

/// `fix_error` and `reorder` in these numbers, and enough of two other kinds for a lesson.
fn kinds(fix_error: usize, reorder: usize) -> Vec<&'static str> {
    let mut kinds = vec!["fix_error"; fix_error];
    kinds.extend(vec!["reorder"; reorder]);
    kinds.extend(["choose_answer"; 6]);
    kinds.extend(["fill_blank"; 6]);
    kinds
}

fn kinds_of(session: &Value) -> Vec<String> {
    exercises(session)
        .into_iter()
        .map(|(_, kind)| kind)
        .collect()
}

async fn finish_now(api: &Api, user: Uuid, session: &Value) -> Value {
    let reply = finish(api, user, session).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

#[tokio::test]
async fn f08_r09_a_game_round_takes_up_to_eight_of_one_kind() {
    let api = Api::new().await;
    course(&api, &kinds(10, 4)).await;
    let user = Uuid::now_v7();

    for (mode, kind, size) in [(FIX, "fix_error", 8), (BUILD, "reorder", 4)] {
        let session = begin(&api, user, mode).await;
        assert_eq!(session["mode"], mode);
        assert_eq!(session["step"], "practice");
        assert_eq!(session["state"], "open");
        assert_eq!(session["answers"], json!([]));
        assert_eq!(kinds_of(&session), vec![kind; size]);
        for exercise in session["exercises"].as_array().unwrap() {
            for key in ["accepted", "distractors", "explanation", "error_code"] {
                assert!(exercise.get(key).is_none(), "{key}");
            }
        }

        let (first, _) = exercises(&session)[0].clone();
        let answered = answer_right(&api, user, &session, &first).await;
        assert_eq!(answered["correct"], true);
        assert!(!answered["accepted"].as_array().unwrap().is_empty());

        let again = start(&api, user, mode).await;
        assert_eq!(again.status, 200, "{}", again.text());
        let again = again.json();
        assert_eq!(again["session_id"], session["session_id"]);
        assert_eq!(again["exercises"], session["exercises"]);
        assert_eq!(again["answers"], json!([answered]));
    }

    let own = count(
        &api,
        "SELECT count(*) FROM grammar_exercises WHERE kind = 'own_sentence' AND $1::uuid IS NOT NULL",
        user,
    )
    .await;
    assert_eq!(own, 0, "a game asks no own sentence");
}

#[tokio::test]
async fn f08_r09_a_game_needs_four_exercises() {
    let api = Api::new().await;
    let content = Content::standard(&[TOPIC, OTHER]);
    content.edit(&format!("topics/{TOPIC}.json"), |lesson| {
        lesson["exercises"] = files::exercises(TOPIC, &kinds(3, 4));
    });
    publish(&api, &content, &[TOPIC], 1).await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());

    let three = start(&api, user, FIX).await;
    assert_eq!(three.status, 404, "{}", three.text());
    assert_eq!(three.code(), "NOT_ENOUGH_EXERCISES");

    let round = begin(&api, user, BUILD).await;
    let (reported, _) = exercises(&round)[0].clone();
    let report = api
        .post_as(
            user,
            &format!("/api/v1/grammar/exercises/{reported}/report"),
            &json!({"reason": "typo"}),
            Some(&key()),
        )
        .await;
    assert_eq!(report.status, 204, "{}", report.text());
    finish_now(&api, user, &round).await;
    let after = start(&api, user, BUILD).await;
    assert_eq!(after.status, 404, "{}", after.text());
    assert_eq!(after.code(), "NOT_ENOUGH_EXERCISES");
    assert_eq!(start(&api, other, BUILD).await.status, 201);

    let unpublished = start_topic(&api, user, OTHER, BUILD).await;
    assert_eq!(unpublished.status, 404);
    assert_eq!(unpublished.code(), "NOT_FOUND");
}

#[tokio::test]
async fn f08_r09_a_game_never_changes_mastery_reviews_or_errors() {
    let api = Api::new().await;
    course(&api, &kinds(8, 4)).await;
    let user = Uuid::now_v7();
    let lesson = begin(&api, user, "lesson").await;
    for (exercise_id, kind) in exercises(&lesson) {
        if kind != "own_sentence" {
            answer_right(&api, user, &lesson, &exercise_id).await;
        }
    }
    finish_all(&api, user, &lesson).await;
    let results = "SELECT count(*) FROM grammar_review_results WHERE user_id = $1";
    let (standing_before, results_before, today_before) = (
        standing(&api, user).await,
        count(&api, results, user).await,
        today(&api, user).await,
    );
    let (level, _, next_review_at) = standing_before.clone().unwrap();
    assert!(next_review_at.is_some());

    api.clock.advance(60);
    let game = begin(&api, user, FIX).await;
    for (exercise_id, kind) in exercises(&game) {
        let reply = answer(&api, user, &game, &exercise_id, &wrong(&kind)).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert_eq!(reply.json()["correct"], false);
        assert_eq!(reply.json()["error_code"], "SVA-01");
    }
    let finished = finish_now(&api, user, &game).await;

    let summary = &finished["summary"];
    assert_eq!(summary["answered"], 8);
    assert_eq!(summary["correct"], 0);
    assert_eq!(summary["mastery_before"], level.as_str());
    assert_eq!(summary["mastery_after"], level.as_str());
    assert!(summary["next_review_at"].is_string());
    assert_eq!(standing(&api, user).await, standing_before);
    assert_eq!(count(&api, results, user).await, results_before);
    assert_eq!(today(&api, user).await, today_before);
    let stored: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE counted), \
         count(*) FILTER (WHERE correct = false AND error_code = 'SVA-01') \
         FROM grammar_answers WHERE session_id = $1",
    )
    .bind(Uuid::parse_str(game["session_id"].as_str().unwrap()).unwrap())
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(stored, (0, 8));
}

#[tokio::test]
async fn f08_r09_the_score_counts_the_first_answer_of_each_exercise() {
    let api = Api::new().await;
    course(&api, &kinds(4, 0)).await;
    let user = Uuid::now_v7();
    let game = begin(&api, user, FIX).await;
    let list = exercises(&game);
    let (one, two, three) = (&list[0].0, &list[1].0, &list[2].0);

    let first = answer(&api, user, &game, one, &wrong("fix_error")).await;
    assert_eq!(first.status, 200);
    api.clock.advance(1);
    answer_right(&api, user, &game, one).await;
    api.clock.advance(1);
    let (op_id, value) = (Uuid::now_v7(), right(&api, two).await);
    let sent = answer_with(&api, user, &game, op_id, two, &value).await;
    let resent = answer_with(&api, user, &game, op_id, two, &value).await;
    assert_eq!(resent.json(), sent.json());
    api.clock.advance(1);
    answer_right(&api, user, &game, three).await;
    let report = api
        .post_as(
            user,
            &format!("/api/v1/grammar/exercises/{three}/report"),
            &json!({"reason": "typo"}),
            Some(&key()),
        )
        .await;
    assert_eq!(report.status, 204, "{}", report.text());

    let finished = finish_now(&api, user, &game).await;
    assert_eq!(
        finished["summary"],
        json!({
            "answered": 2,
            "correct": 1,
            "mastery_before": "not_started",
            "mastery_after": "not_started",
            "next_review_at": null,
        })
    );
    assert_eq!(finished["state"], "finished");
    assert_eq!(standing(&api, user).await, None);
    let (_, content) = stored(&api, one).await;
    assert_eq!(
        finished["answers"][1]["accepted"], content["accepted"],
        "every answer is graded and explained"
    );
}

#[tokio::test]
async fn f08_r09_a_game_has_no_steps() {
    let api = Api::new().await;
    course(&api, &kinds(4, 4)).await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let game = begin(&api, user, BUILD).await;

    for name in ["practice", "wrap_up", "rule"] {
        let reply = step(&api, user, &game, name).await;
        assert_eq!(reply.status, 422, "{name}");
        assert_eq!(reply.json()["errors"][0]["field"], "step");
        assert_eq!(reply.json()["errors"][0]["code"], "INVALID_STEP");
    }
    let both = json!({"step": "practice", "finished": true});
    assert_eq!(patch(&api, user, &game, &both).await.status, 422);

    let (exercise_id, _) = exercises(&game)[0].clone();
    let value = right(&api, &exercise_id).await;
    let theirs = [
        get(&api, other, &game).await,
        finish(&api, other, &game).await,
        answer(&api, other, &game, &exercise_id, &value).await,
    ];
    let random = json!({"session_id": Uuid::now_v7().to_string()});
    let nothing = [
        get(&api, other, &random).await,
        finish(&api, other, &random).await,
        answer(&api, other, &random, &exercise_id, &value).await,
    ];
    for (reply, expected) in theirs.iter().zip(&nothing) {
        assert_eq!(reply.status, 404, "{}", reply.text());
        assert_eq!(plain(reply), plain(expected));
    }

    finish_now(&api, user, &game).await;
    let again = finish(&api, user, &game).await;
    assert_eq!(again.status, 409);
    assert_eq!(again.code(), "SESSION_FINISHED");
    assert_eq!(start(&api, user, BUILD).await.status, 201);
}
