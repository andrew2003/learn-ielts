//! The grammar level check (F08-R05).

#![cfg(test)]

use futures_util::future::join_all;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::grammar_files::{self as files, Content};
use crate::support::grammar_sessions::{
    count, exercises, hold, key, publish, right, start_topic, stored, wrong,
};
use crate::support::{Api, Reply};

const PATH: &str = "/api/v1/grammar/placement";
const KINDS: [&str; 12] = [
    "choose_answer",
    "fill_blank",
    "verb_form",
    "choose_answer",
    "choose_answer",
    "fill_blank",
    "choose_answer",
    "fill_blank",
    "verb_form",
    "choose_answer",
    "choose_answer",
    "fill_blank",
];

async fn course(api: &Api, codes: &[&str]) -> Content {
    let content = Content::standard(codes);
    for code in codes {
        content.edit(&format!("topics/{code}.json"), |lesson| {
            lesson["exercises"] = files::exercises(code, &KINDS);
        });
    }
    publish(api, &content, codes, 1).await;
    content
}

const TWO_PER_LEVEL: [&str; 8] = [
    "GR-1-01", "GR-1-02", "GR-2-01", "GR-2-02", "GR-3-01", "GR-3-02", "GR-4-01", "GR-4-02",
];

async fn get(api: &Api, user: Uuid) -> Reply {
    api.get_as(user, PATH).await
}

async fn post(api: &Api, user: Uuid, body: &Value) -> Reply {
    api.post_as(user, PATH, body, Some(&key())).await
}

fn ids(reply: &Reply) -> Vec<String> {
    reply.json()["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|question| question["exercise_id"].as_str().unwrap().to_owned())
        .collect()
}

/// Answers for the questions: per level, the first `right_per_level[level]` rightly.
async fn answers(api: &Api, questions: &[String], right_per_level: &[usize]) -> Value {
    let mut out = Vec::new();
    for (index, id) in questions.iter().enumerate() {
        let level = index / 2;
        let within = index % 2;
        let wants_right = right_per_level
            .get(level)
            .is_some_and(|count| within < *count);
        let (kind, _) = stored(api, id).await;
        let value = if wants_right {
            right(api, id).await
        } else {
            wrong(&kind)
        };
        out.push(json!({"exercise_id": id, "value": value}));
    }
    json!({"answers": out})
}

fn field_error(reply: &Reply, field: &str, code: &str) {
    assert_eq!(reply.status, 422, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["errors"][0]["field"], field, "{body}");
    assert_eq!(body["errors"][0]["code"], code, "{body}");
}

#[tokio::test]
async fn f08_r05_get_placement_picks_two_per_level_and_never_sends_keys() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let reply = get(&api, user).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["state"], "not_done");
    assert_eq!(body["level"], Value::Null);
    let questions = body["questions"].as_array().unwrap();
    assert_eq!(questions.len(), 8);
    for (index, question) in questions.iter().enumerate() {
        let id = question["exercise_id"].as_str().unwrap();
        let level: i32 = sqlx::query_scalar(
            "SELECT t.level::int FROM grammar_exercises e \
             JOIN grammar_topics t ON t.code = e.topic_code WHERE e.exercise_id = $1",
        )
        .bind(Uuid::parse_str(id).unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
        assert_eq!(usize::try_from(level).unwrap(), index / 2 + 1);
        assert_ne!(question["kind"], "reorder");
    }
    let text = reply.text();
    for word in ["accepted", "explanation", "\"correct\"", "distractors"] {
        assert!(!text.contains(word), "{word} in {text}");
    }
}

#[tokio::test]
async fn f08_r05_two_gets_return_the_same_questions_even_after_new_exercises_arrive() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let first = ids(&get(&api, user).await);
    sqlx::query(
        "INSERT INTO grammar_exercises (exercise_id, topic_code, lesson_version, source_ref, kind, \
         origin, state, error_code, content, content_hash, created_at) \
         SELECT gen_random_uuid(), topic_code, NULL, NULL, kind, origin, 'active', error_code, \
         content, encode(sha256(random()::text::bytea), 'hex'), now() FROM grammar_exercises \
         WHERE topic_code LIKE 'GR-%' LIMIT 12",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(ids(&get(&api, user).await), first);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f08_r05_two_simultaneous_first_gets_store_one_set() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let replies = join_all((0..8).map(|_| get(&api, user))).await;
    let first = ids(&replies[0]);
    assert_eq!(first.len(), 8);
    for reply in &replies {
        assert_eq!(reply.status, 200);
        assert_eq!(ids(reply), first);
    }
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_placements WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn f08_r05_all_right_places_at_level_4_and_a_wrong_level_two_stops_at_2() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let questions = ids(&get(&api, a).await);
    let reply = post(&api, a, &answers(&api, &questions, &[2, 2, 2, 2]).await).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json(), json!({"state": "done", "level": 4}));
    let questions = ids(&get(&api, b).await);
    let reply = post(&api, b, &answers(&api, &questions, &[2, 1, 2, 2]).await).await;
    assert_eq!(reply.json(), json!({"state": "done", "level": 2}));
    let after = get(&api, b).await.json();
    assert_eq!(after["state"], "done");
    assert_eq!(after["level"], 2);
    assert_eq!(after["questions"], json!([]));
}

#[tokio::test]
async fn f08_r05_unanswered_questions_count_as_wrong() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let questions = ids(&get(&api, user).await);
    let mut body = answers(&api, &questions, &[2, 2, 2, 2]).await;
    let first_level: Vec<Value> = body["answers"]
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .cloned()
        .collect();
    body["answers"] = json!(first_level);
    let reply = post(&api, user, &body).await;
    assert_eq!(reply.json(), json!({"state": "done", "level": 2}));
}

#[tokio::test]
async fn f08_r05_skip_keeps_level_null_and_the_next_new_lesson_starts_at_level_1() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    get(&api, user).await;
    let reply = post(&api, user, &json!({"skip": true})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json(), json!({"state": "skipped", "level": null}));
    let after = get(&api, user).await.json();
    assert_eq!(after["state"], "skipped");
    assert_eq!(after["level"], Value::Null);
    assert_eq!(after["questions"], json!([]));
    let mut conn = api.db.pool.acquire().await.unwrap();
    let level = learning::store::grammar_placement::effective_level(&mut conn, user)
        .await
        .unwrap();
    assert_eq!(level, 1);
    for code in ["GR-4-01", "GR-3-02"] {
        let lesson = api
            .get_as(user, &format!("/api/v1/grammar/topics/{code}/lesson"))
            .await;
        assert_eq!(lesson.status, 200, "{}", lesson.text());
    }
}

#[tokio::test]
async fn f08_r05_skip_without_reading_first_works() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let reply = post(&api, user, &json!({"skip": true})).await;
    assert_eq!(reply.json(), json!({"state": "skipped", "level": null}));
}

#[tokio::test]
async fn f08_r05_a_second_post_changes_nothing() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let questions = ids(&get(&api, user).await);
    let body = answers(&api, &questions, &[2, 2, 2, 0]).await;
    let first_key = key();
    let first = api.post_as(user, PATH, &body, Some(&first_key)).await;
    assert_eq!(first.json(), json!({"state": "done", "level": 4}));
    let again = post(&api, user, &json!({"skip": true})).await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json(), json!({"state": "done", "level": 4}));
    let replay = api.post_as(user, PATH, &body, Some(&first_key)).await;
    assert_eq!(replay.json(), first.json());
    assert_eq!(
        replay.header("Idempotent-Replayed").as_deref(),
        Some("true")
    );
}

#[tokio::test]
async fn f08_r05_an_exercise_outside_the_set_is_422() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let questions = ids(&get(&api, user).await);
    let outside: String = sqlx::query_scalar(
        "SELECT exercise_id::text FROM grammar_exercises \
         WHERE NOT (exercise_id::text = ANY($1)) LIMIT 1",
    )
    .bind(&questions)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    let reply = post(
        &api,
        user,
        &json!({"answers": [{"exercise_id": outside, "value": "a"}]}),
    )
    .await;
    field_error(&reply, "answers", "NOT_IN_PLACEMENT");
    let twice = json!({"answers": [
        {"exercise_id": questions[0], "value": "a"},
        {"exercise_id": questions[0], "value": "b"},
    ]});
    field_error(&post(&api, user, &twice).await, "answers", "DUPLICATE");
    let both = json!({"skip": true, "answers": [{"exercise_id": questions[0], "value": "a"}]});
    assert_eq!(post(&api, user, &both).await.status, 422);
    assert_eq!(get(&api, user).await.json()["state"], "not_done");
}

#[tokio::test]
async fn f08_r05_placement_never_touches_mastery_or_answers() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let user = Uuid::now_v7();
    let questions = ids(&get(&api, user).await);
    post(&api, user, &answers(&api, &questions, &[2, 2, 0, 0]).await).await;
    let counts = [
        count(
            &api,
            "SELECT count(*) FROM grammar_mastery WHERE user_id = $1",
            user,
        )
        .await,
        count(
            &api,
            "SELECT count(*) FROM grammar_review_results WHERE user_id = $1",
            user,
        )
        .await,
        count(
            &api,
            "SELECT count(*) FROM grammar_answers WHERE user_id = $1",
            user,
        )
        .await,
    ];
    assert_eq!(counts, [0, 0, 0]);
}

#[tokio::test]
async fn f08_r05_user_b_cannot_use_user_a_set() {
    let api = Api::new().await;
    let _content = course(&api, &TWO_PER_LEVEL).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let questions_a = ids(&get(&api, a).await);
    let questions_b = ids(&get(&api, b).await);
    let foreign: Vec<String> = questions_a
        .iter()
        .filter(|id| !questions_b.contains(id))
        .cloned()
        .collect();
    let target = if foreign.is_empty() {
        sqlx::query_scalar(
            "SELECT exercise_id::text FROM grammar_exercises \
             WHERE NOT (exercise_id::text = ANY($1)) LIMIT 1",
        )
        .bind(&questions_b)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
    } else {
        foreign[0].clone()
    };
    let reply = post(
        &api,
        b,
        &json!({"answers": [{"exercise_id": target, "value": "a"}]}),
    )
    .await;
    field_error(&reply, "answers", "NOT_IN_PLACEMENT");
    let row: (String, Option<i16>) =
        sqlx::query_as("SELECT state, level FROM grammar_placements WHERE user_id = $1")
            .bind(a)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(row, ("not_done".to_owned(), None));
}

#[tokio::test]
async fn f08_r05_fewer_than_four_questions_is_404_not_enough_exercises() {
    let api = Api::new().await;
    let _content = course(&api, &["GR-1-01"]).await;
    hold(&api, "GR-1-01", &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]).await;
    let reply = get(&api, Uuid::now_v7()).await;
    assert_eq!(reply.status, 404, "{}", reply.text());
    assert_eq!(reply.code(), "NOT_ENOUGH_EXERCISES");
}

#[tokio::test]
async fn f08_r05_missing_idempotency_key_is_400_and_no_token_is_401() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let reply = api.post_as(user, PATH, &json!({"skip": true}), None).await;
    assert_eq!(reply.status, 400);
    let bare = api
        .send(
            axum::http::Request::get(PATH)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(bare.status, 401);
}

/// Level 1 has `first` active exercises, every other level two (the rest are held back).
async fn small_course(api: &Api, first: usize) -> Content {
    let codes = ["GR-1-01", "GR-2-01", "GR-3-01", "GR-4-01"];
    let content = course(api, &codes).await;
    for code in codes {
        let size = if code == "GR-1-01" { first } else { 2 };
        let held: Vec<usize> = (size + 1..=KINDS.len()).collect();
        hold(api, code, &held).await;
    }
    content
}

fn report_path(id: &str) -> String {
    format!("/api/v1/grammar/exercises/{id}/report")
}

#[tokio::test]
async fn f08_r02_reporting_a_placement_question_hides_it_for_the_reporter_only() {
    let api = Api::new().await;
    let _content = small_course(&api, 2).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let questions = ids(&get(&api, a).await);
    assert_eq!(questions.len(), 8);
    let reported = questions[2].clone();
    let reply = api
        .post_as(
            a,
            &report_path(&reported),
            &json!({"reason": "wrong_answer"}),
            Some(&key()),
        )
        .await;
    assert_eq!(reply.status, 204, "{}", reply.text());
    let again = ids(&get(&api, a).await);
    assert_eq!(again.len(), 7);
    assert!(!again.contains(&reported));
    assert!(ids(&get(&api, b).await).contains(&reported));
}

#[tokio::test]
async fn f08_r05_an_answer_to_a_reported_question_of_the_set_is_ignored_not_refused() {
    let api = Api::new().await;
    let _content = small_course(&api, 2).await;
    let user = Uuid::now_v7();
    let questions = ids(&get(&api, user).await);
    let reported = questions[2].clone();
    let reply = api
        .post_as(
            user,
            &report_path(&reported),
            &json!({"reason": "typo"}),
            Some(&key()),
        )
        .await;
    assert_eq!(reply.status, 204);
    let twice = json!({"answers": [
        {"exercise_id": reported, "value": "a"},
        {"exercise_id": reported, "value": "b"},
    ]});
    field_error(&post(&api, user, &twice).await, "answers", "DUPLICATE");
    let body = answers(&api, &questions, &[2, 2, 2, 2]).await;
    let reply = post(&api, user, &body).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json(), json!({"state": "done", "level": 4}));
    let (asked, correct): (i16, i16) =
        sqlx::query_as("SELECT asked, correct FROM grammar_placements WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!((asked, correct), (7, 7));
}

#[tokio::test]
async fn f08_r02_an_exercise_reported_before_the_first_read_never_enters_the_check() {
    let api = Api::new().await;
    let _content = small_course(&api, 6).await;
    let user = Uuid::now_v7();
    let started = start_topic(&api, user, "GR-1-01", "lesson").await;
    assert_eq!(started.status, 201, "{}", started.text());
    let served: Vec<String> = exercises(&started.json())
        .into_iter()
        .filter(|(_, kind)| kind != "own_sentence")
        .map(|(id, _)| id)
        .collect();
    assert_eq!(served.len(), 6);
    for id in &served[..5] {
        let reply = api
            .post_as(
                user,
                &report_path(id),
                &json!({"reason": "unclear"}),
                Some(&key()),
            )
            .await;
        assert_eq!(reply.status, 204, "{}", reply.text());
    }
    let questions = ids(&get(&api, user).await);
    assert_eq!(questions.len(), 7);
    for id in &served[..5] {
        assert!(!questions.contains(id), "{id} was reported");
    }
    assert!(questions.contains(&served[5]));
}
