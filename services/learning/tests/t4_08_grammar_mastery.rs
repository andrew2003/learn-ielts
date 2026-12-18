//! Part 3 of the grammar sessions: finishing, mastery, the review schedule and the questions of
//! a review (F08-R03, F08-R11). Dates are written by hand; the study day starts at 17:00 UTC.

#![cfg(test)]

use std::collections::BTreeSet;

use learning::grammar::{ExerciseKind, ExerciseState, Origin};
use learning::store::grammar::{NewExercise, insert_exercise};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::Api;
use crate::support::grammar_files::{self as files, Content};
use crate::support::grammar_sessions::{
    TOPIC, answer_right, at, begin, count, eight, exercises, finish, finish_all, go_to_due, hold,
    key, patch, publish, run_review, standing, walk_to_wrap_up,
};

const START: &str = "2027-03-10T03:00:00Z";

async fn api_with_lesson() -> Api {
    let api = Api::new().await;
    eight(&api).await;
    api.clock.set(at(START));
    api
}

/// A learner who finished the lesson at [`START`]: learning, stage 0, due at 17:00 UTC.
async fn learner(api: &Api) -> Uuid {
    let user = Uuid::now_v7();
    let session = begin(api, user, "lesson").await;
    finish_all(api, user, &session).await;
    user
}

async fn results(api: &Api, user: Uuid) -> i64 {
    count(
        api,
        "SELECT count(*) FROM grammar_review_results WHERE user_id = $1",
        user,
    )
    .await
}

async fn level_changed_at(api: &Api, user: Uuid) -> OffsetDateTime {
    sqlx::query_scalar("SELECT level_changed_at FROM grammar_mastery WHERE user_id = $1")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f08_r03_lesson_finish_starts_the_topic() {
    let api = api_with_lesson().await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    for (exercise, _) in exercises(&session).iter().take(3) {
        answer_right(&api, user, &session, exercise).await;
    }
    let done = finish_all(&api, user, &session).await;
    assert_eq!(done["state"], "finished");
    assert_eq!(
        done["summary"],
        json!({
            "answered": 3,
            "correct": 3,
            "mastery_before": "not_started",
            "mastery_after": "learning",
            "next_review_at": "2027-03-10T17:00:00Z",
        })
    );
    assert_eq!(
        standing(&api, user).await,
        Some(("learning".to_owned(), 0, Some(at("2027-03-10T17:00:00Z"))))
    );
    assert_eq!(results(&api, user).await, 0);

    let second = finish(&api, user, &session).await;
    assert_eq!(second.status, 409);
    assert_eq!(second.code(), "SESSION_FINISHED");

    api.clock.advance(5 * 86_400);
    let later = begin(&api, user, "lesson").await;
    let again = finish_all(&api, user, &later).await;
    assert_eq!(again["summary"]["mastery_before"], "learning");
    assert_eq!(again["summary"]["mastery_after"], "learning");
    assert_eq!(again["summary"]["next_review_at"], "2027-03-10T17:00:00Z");
    assert_eq!(
        standing(&api, user).await,
        Some(("learning".to_owned(), 0, Some(at("2027-03-10T17:00:00Z"))))
    );
    assert_eq!(level_changed_at(&api, user).await, at(START));
}

#[tokio::test]
async fn f08_r03_review_schedule_follows_1_3_7_16_35() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;
    for (stage, due) in [
        (1, "2027-03-13T17:00:00Z"),
        (2, "2027-03-20T17:00:00Z"),
        (3, "2027-04-05T17:00:00Z"),
        (4, "2027-05-10T17:00:00Z"),
        (5, "2027-06-14T17:00:00Z"),
        (5, "2027-07-19T17:00:00Z"),
    ] {
        go_to_due(&api, user).await;
        let done = run_review(&api, user, 8, 8).await;
        assert_eq!(done["summary"]["answered"], 8);
        assert_eq!(done["summary"]["correct"], 8);
        assert_eq!(done["summary"]["next_review_at"], due);
        let (_, now_stage, next) = standing(&api, user).await.unwrap();
        assert_eq!((now_stage, next), (stage, Some(at(due))), "{due}");
    }
    // 6 of 8 is 75 %: the stage stays and the same interval starts again.
    go_to_due(&api, user).await;
    run_review(&api, user, 6, 8).await;
    let (_, stage, next) = standing(&api, user).await.unwrap();
    assert_eq!((stage, next), (5, Some(at("2027-08-23T17:00:00Z"))));
    // 4 of 8 starts again at stage 0 with one day.
    go_to_due(&api, user).await;
    run_review(&api, user, 4, 8).await;
    let (_, stage, next) = standing(&api, user).await.unwrap();
    assert_eq!((stage, next), (0, Some(at("2027-08-24T17:00:00Z"))));

    // 7 of 8 is 87.5 %: good.
    api.clock.set(at(START));
    let other = learner(&api).await;
    go_to_due(&api, other).await;
    run_review(&api, other, 7, 8).await;
    let (_, stage, _) = standing(&api, other).await.unwrap();
    assert_eq!(stage, 1);
}

#[tokio::test]
async fn f08_r03_early_review_does_not_move_the_stage() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;
    api.clock.advance(3_600);
    let done = run_review(&api, user, 8, 8).await;
    assert_eq!(done["summary"]["next_review_at"], "2027-03-10T17:00:00Z");
    assert_eq!(
        standing(&api, user).await,
        Some(("learning".to_owned(), 0, Some(at("2027-03-10T17:00:00Z"))))
    );
    assert_eq!(results(&api, user).await, 1);
    let kept: (i16, i16) =
        sqlx::query_as("SELECT answered, correct FROM grammar_review_results WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(kept, (8, 8));
}

#[tokio::test]
async fn f08_r03_a_short_review_records_nothing() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;
    go_to_due(&api, user).await;
    let done = run_review(&api, user, 5, 5).await;
    assert_eq!(done["summary"]["answered"], 5);
    assert_eq!(done["summary"]["correct"], 5);
    assert_eq!(results(&api, user).await, 0);
    assert_eq!(
        standing(&api, user).await,
        Some(("learning".to_owned(), 0, Some(at("2027-03-10T17:00:00Z"))))
    );
    assert_eq!(done["summary"]["next_review_at"], "2027-03-10T17:00:00Z");
}

#[tokio::test]
async fn f08_r03_good_at_exercises_needs_two_good_reviews_on_two_days() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;
    // Two good reviews on one study day: still learning.
    api.clock.set(at("2027-03-10T04:00:00Z"));
    run_review(&api, user, 8, 8).await;
    api.clock.set(at("2027-03-10T05:00:00Z"));
    run_review(&api, user, 8, 8).await;
    assert_eq!(standing(&api, user).await.unwrap().0, "learning");
    // A third on the next day.
    api.clock.set(at("2027-03-11T03:00:00Z"));
    let done = run_review(&api, user, 8, 8).await;
    assert_eq!(done["summary"]["mastery_before"], "learning");
    assert_eq!(done["summary"]["mastery_after"], "good_at_exercises");
    assert_eq!(standing(&api, user).await.unwrap().0, "good_at_exercises");

    // Two good ones with a 75 % review between them: not enough.
    api.clock.set(at(START));
    let other = learner(&api).await;
    api.clock.set(at("2027-03-10T04:00:00Z"));
    run_review(&api, other, 8, 8).await;
    api.clock.set(at("2027-03-11T04:00:00Z"));
    run_review(&api, other, 6, 8).await;
    api.clock.set(at("2027-03-12T04:00:00Z"));
    run_review(&api, other, 8, 8).await;
    assert_eq!(standing(&api, other).await.unwrap().0, "learning");
}

#[tokio::test]
async fn f08_r03_the_level_never_reaches_usable() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;
    let mut seen = Vec::new();
    for day in 0..10 {
        api.clock.set(at(START) + time::Duration::days(day));
        let done = run_review(&api, user, 8, 8).await;
        seen.push(done.to_string());
    }
    assert_eq!(standing(&api, user).await.unwrap().0, "good_at_exercises");
    assert!(seen.iter().all(|text| !text.contains("usable")));
    let usable: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_mastery WHERE level = 'usable'")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(usable, 0);
    assert_eq!(results(&api, user).await, 10);
}

#[tokio::test]
async fn f08_r11_two_poor_reviews_step_one_level_back() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;
    api.clock.set(at("2027-03-10T04:00:00Z"));
    run_review(&api, user, 8, 8).await;
    api.clock.set(at("2027-03-11T03:00:00Z"));
    run_review(&api, user, 8, 8).await;
    assert_eq!(standing(&api, user).await.unwrap().0, "good_at_exercises");
    let before = level_changed_at(&api, user).await;
    assert_eq!(before, at("2027-03-11T03:00:00Z"));

    // One poor review: still "good at exercises", back to stage 0, due in a day.
    go_to_due(&api, user).await;
    let first = run_review(&api, user, 4, 8).await;
    assert_eq!(first["summary"]["mastery_after"], "good_at_exercises");
    let (level, stage, next) = standing(&api, user).await.unwrap();
    assert_eq!((level.as_str(), stage), ("good_at_exercises", 0));
    assert_eq!(next, Some(at("2027-03-14T17:00:00Z")));
    assert_eq!(level_changed_at(&api, user).await, before);

    // A second one on the next day: one level back.
    go_to_due(&api, user).await;
    let moment = api.now();
    let second = run_review(&api, user, 4, 8).await;
    assert_eq!(second["summary"]["mastery_before"], "good_at_exercises");
    assert_eq!(second["summary"]["mastery_after"], "learning");
    assert_eq!(standing(&api, user).await.unwrap().0, "learning");
    assert_eq!(level_changed_at(&api, user).await, moment);

    // A good review after that does not bring the level back by itself.
    go_to_due(&api, user).await;
    run_review(&api, user, 8, 8).await;
    assert_eq!(standing(&api, user).await.unwrap().0, "learning");

    // From "learning" two poor reviews change nothing.
    api.clock.set(at(START));
    let other = learner(&api).await;
    go_to_due(&api, other).await;
    run_review(&api, other, 3, 8).await;
    go_to_due(&api, other).await;
    run_review(&api, other, 3, 8).await;
    let (level, stage, _) = standing(&api, other).await.unwrap();
    assert_eq!((level.as_str(), stage), ("learning", 0));
}

/// Sixteen exercises of four kinds: twelve from the file and four made later.
async fn sixteen(api: &Api) {
    let content = Content::standard(&[TOPIC]);
    let kinds: Vec<&str> = ["choose_answer", "fill_blank", "fix_error"]
        .iter()
        .flat_map(|kind| std::iter::repeat_n(*kind, 4))
        .collect();
    content.edit(&format!("topics/{TOPIC}.json"), |lesson| {
        lesson["exercises"] = files::exercises(TOPIC, &kinds);
    });
    publish(api, &content, &[TOPIC], 1).await;
    let mut conn = api.db.pool.acquire().await.unwrap();
    for number in 1..=4 {
        let made = json!({
            "instruction": {"vi": "Bai", "en": format!("Made later {number}.")},
            "text": "The boy kicked the ball.",
            "options": [],
            "pieces": [],
            "accepted": ["The ball was kicked by the boy."],
            "distractors": [],
            "explanation": {"vi": "Vi", "en": "En"},
        });
        let hash: String = Uuid::now_v7().simple().to_string().repeat(2);
        insert_exercise(
            &mut conn,
            &NewExercise {
                exercise_id: Uuid::now_v7(),
                topic_code: TOPIC,
                lesson_version: None,
                source_ref: None,
                kind: ExerciseKind::Rewrite,
                origin: Origin::AiChecked,
                state: ExerciseState::Active,
                error_code: "SVA-01",
                content: &made,
                content_hash: &hash,
            },
            api.now(),
        )
        .await
        .unwrap();
    }
}

fn ids_of(session: &Value) -> BTreeSet<String> {
    exercises(session).into_iter().map(|(id, _)| id).collect()
}

#[tokio::test]
async fn f08_r03_a_review_asks_different_questions() {
    let api = Api::new().await;
    sixteen(&api).await;
    api.clock.set(at(START));
    let user = learner(&api).await;

    let one = run_review(&api, user, 8, 8).await;
    api.clock.advance(3_600);
    let two = run_review(&api, user, 8, 8).await;
    api.clock.advance(3_600);
    let three = run_review(&api, user, 8, 8).await;
    let (one, two, three) = (ids_of(&one), ids_of(&two), ids_of(&three));
    assert_eq!((one.len(), two.len(), three.len()), (8, 8, 8));
    assert!(one.is_disjoint(&two));
    assert!(two.is_disjoint(&three));
    assert_eq!(one, three, "the eight answered longest ago come first");

    // A pool of six leaves no choice: every review asks the same six.
    let small = Api::new().await;
    eight(&small).await;
    hold(&small, TOPIC, &[7, 8]).await;
    small.clock.set(at(START));
    let user = learner(&small).await;
    let first = run_review(&small, user, 6, 6).await;
    small.clock.advance(3_600);
    let second = run_review(&small, user, 6, 6).await;
    assert_eq!(ids_of(&first).len(), 6);
    assert_eq!(ids_of(&first), ids_of(&second));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f08_r03_finish_is_atomic_and_single() {
    let api = api_with_lesson().await;
    let user = learner(&api).await;

    // A lesson and a review of one topic finishing together.
    let lesson = begin(&api, user, "lesson").await;
    let review = begin(&api, user, "review").await;
    for (exercise, _) in exercises(&review).iter().take(6) {
        answer_right(&api, user, &review, exercise).await;
    }
    walk_to_wrap_up(&api, user, &lesson).await;
    walk_to_wrap_up(&api, user, &review).await;
    let (one, two) = tokio::join!(finish(&api, user, &lesson), finish(&api, user, &review));
    assert_eq!(
        (one.status, two.status),
        (200, 200),
        "{} {}",
        one.text(),
        two.text()
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM grammar_mastery WHERE user_id = $1")
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
    assert_eq!(results(&api, user).await, 1);

    // The same finish sent twice with one key: one result.
    api.clock.advance(3_600);
    let again = begin(&api, user, "review").await;
    for (exercise, _) in exercises(&again).iter().take(8) {
        answer_right(&api, user, &again, exercise).await;
    }
    walk_to_wrap_up(&api, user, &again).await;
    let same = key();
    let body = json!({"finished": true});
    let path = crate::support::grammar_sessions::path(&again);
    let first = api.patch_as(user, &path, &body, Some(&same)).await;
    let replay = api.patch_as(user, &path, &body, Some(&same)).await;
    assert_eq!((first.status, replay.status), (200, 200));
    assert_eq!(first.json(), replay.json());
    assert_eq!(
        replay.header("Idempotent-Replayed").as_deref(),
        Some("true")
    );
    assert_eq!(results(&api, user).await, 2);

    // A failure after the result was written leaves the session open and no result.
    api.clock.advance(3_600);
    let broken = begin(&api, user, "review").await;
    for (exercise, _) in exercises(&broken).iter().take(8) {
        answer_right(&api, user, &broken, exercise).await;
    }
    walk_to_wrap_up(&api, user, &broken).await;
    let before = standing(&api, user).await;
    sqlx::query(
        "CREATE FUNCTION grammar_test_refuse() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'refused' USING ERRCODE = '23514'; END; $$",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER grammar_test_refuse BEFORE UPDATE ON grammar_mastery \
         FOR EACH ROW EXECUTE FUNCTION grammar_test_refuse()",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    let failed = finish(&api, user, &broken).await;
    assert_eq!(failed.status, 500, "{}", failed.text());
    let open: String =
        sqlx::query_scalar("SELECT state FROM grammar_sessions WHERE session_id = $1")
            .bind(Uuid::parse_str(broken["session_id"].as_str().unwrap()).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(open, "open");
    assert_eq!(results(&api, user).await, 2);
    assert_eq!(standing(&api, user).await, before);
    sqlx::query("DROP TRIGGER grammar_test_refuse ON grammar_mastery")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let healed = patch(&api, user, &broken, &json!({"finished": true})).await;
    assert_eq!(healed.status, 200, "{}", healed.text());
    assert_eq!(results(&api, user).await, 3);
}
