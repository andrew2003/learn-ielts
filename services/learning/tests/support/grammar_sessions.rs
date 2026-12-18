//! Helpers of the grammar session tests: a published lesson, and the calls of a session.

use common::events::UuidV7Generator;
use learning::grammar::loader;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::grammar_files::{self as files, Content};
use super::{Api, Reply};

pub const TOPIC: &str = "GR-2-04";
pub const OTHER: &str = "GR-2-05";
pub const SESSIONS: &str = "/api/v1/grammar/sessions";

/// Twelve exercises. The first eight cover every graded kind; [`hold_extra`] puts the last four
/// aside so that a session asks exactly the first eight.
pub const EIGHT_AND_FOUR: [&str; 12] = [
    "choose_answer",
    "fill_blank",
    "verb_form",
    "fix_error",
    "reorder",
    "combine",
    "rewrite",
    "choose_answer",
    "choose_answer",
    "choose_answer",
    "choose_answer",
    "choose_answer",
];

pub fn at(text: &str) -> OffsetDateTime {
    OffsetDateTime::parse(text, &Rfc3339).unwrap()
}

pub fn key() -> String {
    Uuid::now_v7().to_string()
}

/// Loads the folder (the topics in `publish` come with a review record, so they are checked)
/// and opens those topics to learners.
pub async fn publish(api: &Api, content: &Content, publish: &[&str], version: u32) {
    for code in publish {
        content.write(
            &format!("reviews/{code}-v{version}.json"),
            &json!({"rubric": "test"}),
        );
    }
    let folder = loader::check_folder(content.path()).unwrap_or_else(|found| panic!("{found:?}"));
    loader::load(&api.db.pool, &folder, api.now(), &UuidV7Generator)
        .await
        .unwrap();
    let codes: Vec<String> = publish.iter().map(|code| (*code).to_owned()).collect();
    loader::publish(&api.db.pool, "test", &codes, api.now())
        .await
        .unwrap();
}

/// The topic [`TOPIC`] with these kinds of exercises, published as version 1.
pub async fn course(api: &Api, kinds: &[&str]) -> Content {
    let content = Content::standard(&[TOPIC]);
    content.edit(&format!("topics/{TOPIC}.json"), |lesson| {
        lesson["exercises"] = files::exercises(TOPIC, kinds);
    });
    publish(api, &content, &[TOPIC], 1).await;
    content
}

/// The same with the first eight exercises only asked.
pub async fn eight(api: &Api) -> Content {
    let content = course(api, &EIGHT_AND_FOUR).await;
    hold(api, TOPIC, &[9, 10, 11, 12]).await;
    content
}

/// Takes exercises of the file (numbers from 1) out of the practice pool.
pub async fn hold(api: &Api, code: &str, numbers: &[usize]) {
    let refs: Vec<String> = numbers
        .iter()
        .map(|number| format!("{code}-E{number:02}"))
        .collect();
    sqlx::query(
        "UPDATE grammar_exercises SET state = 'held' WHERE topic_code = $1 AND source_ref = ANY($2)",
    )
    .bind(code)
    .bind(&refs)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

/// Version `n + 1` of the lesson, changed by `change`, published; the record of the old one goes.
pub async fn next_version(
    api: &Api,
    content: &Content,
    code: &str,
    change: impl FnOnce(&mut Value),
) {
    let path = format!("topics/{code}.json");
    let mut version = 0;
    content.edit(&path, |lesson| {
        version = lesson["version"].as_u64().unwrap() + 1;
        lesson["version"] = json!(version);
        change(lesson);
    });
    let old = content
        .path()
        .join(format!("reviews/{code}-v{}.json", version - 1));
    let _ = std::fs::remove_file(old);
    publish(api, content, &[code], u32::try_from(version).unwrap()).await;
}

pub async fn start_topic(api: &Api, user: Uuid, topic: &str, mode: &str) -> Reply {
    api.post_as(
        user,
        SESSIONS,
        &json!({"topic_code": topic, "mode": mode}),
        Some(&key()),
    )
    .await
}

pub async fn start(api: &Api, user: Uuid, mode: &str) -> Reply {
    start_topic(api, user, TOPIC, mode).await
}

/// A session that is started now (`201`).
pub async fn begin(api: &Api, user: Uuid, mode: &str) -> Value {
    let reply = start(api, user, mode).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

pub fn path(session: &Value) -> String {
    format!("{SESSIONS}/{}", session["session_id"].as_str().unwrap())
}

pub async fn get(api: &Api, user: Uuid, session: &Value) -> Reply {
    api.get_as(user, &path(session)).await
}

pub async fn patch(api: &Api, user: Uuid, session: &Value, body: &Value) -> Reply {
    api.patch_as(user, &path(session), body, Some(&key())).await
}

pub async fn step(api: &Api, user: Uuid, session: &Value, step: &str) -> Reply {
    patch(api, user, session, &json!({"step": step})).await
}

/// `(exercise_id, kind)` of a session in order.
pub fn exercises(session: &Value) -> Vec<(String, String)> {
    session["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|exercise| {
            (
                exercise["exercise_id"].as_str().unwrap().to_owned(),
                exercise["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// The stored kind and content of an exercise, keys included (the test may look, the learner may not).
pub async fn stored(api: &Api, exercise_id: &str) -> (String, Value) {
    let id = Uuid::parse_str(exercise_id).unwrap();
    let (kind, content): (String, sqlx::types::Json<Value>) =
        sqlx::query_as("SELECT kind, content FROM grammar_exercises WHERE exercise_id = $1")
            .bind(id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    (kind, content.0)
}

/// A value the grader accepts for the exercise.
pub async fn right(api: &Api, exercise_id: &str) -> Value {
    let (kind, content) = stored(api, exercise_id).await;
    let accepted = content["accepted"][0].as_str().unwrap_or("").to_owned();
    match kind.as_str() {
        "reorder" => {
            let lower = accepted.to_lowercase();
            let mut pieces: Vec<(usize, String)> = content["pieces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|piece| {
                    let piece = piece.as_str().unwrap().to_owned();
                    (lower.find(&piece.to_lowercase()).unwrap(), piece)
                })
                .collect();
            pieces.sort();
            json!(
                pieces
                    .into_iter()
                    .map(|(_, piece)| piece)
                    .collect::<Vec<_>>()
            )
        }
        "own_sentence" => json!("I live in a small house near the river."),
        _ => json!(accepted),
    }
}

/// A value the grader refuses.
pub fn wrong(kind: &str) -> Value {
    if kind == "reorder" {
        json!(["is", "in this river", "the water", "cold"])
    } else {
        json!("zzz")
    }
}

pub async fn answer_with(
    api: &Api,
    user: Uuid,
    session: &Value,
    op_id: Uuid,
    exercise_id: &str,
    value: &Value,
) -> Reply {
    api.post_as(
        user,
        &format!("{}/answers", path(session)),
        &json!({"op_id": op_id, "exercise_id": exercise_id, "value": value}),
        Some(&key()),
    )
    .await
}

pub async fn answer(
    api: &Api,
    user: Uuid,
    session: &Value,
    exercise_id: &str,
    value: &Value,
) -> Reply {
    answer_with(api, user, session, Uuid::now_v7(), exercise_id, value).await
}

/// Answers the exercise rightly (`200`).
pub async fn answer_right(api: &Api, user: Uuid, session: &Value, exercise_id: &str) -> Value {
    let value = right(api, exercise_id).await;
    let reply = answer(api, user, session, exercise_id, &value).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// Moves the session to its last step, one step at a time.
pub async fn walk_to_wrap_up(api: &Api, user: Uuid, session: &Value) {
    let steps: &[&str] = if session["mode"] == "review" {
        &["wrap_up"]
    } else {
        &["rule", "practice", "use", "wrap_up"]
    };
    for next in steps {
        let reply = step(api, user, session, next).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
}

pub async fn finish(api: &Api, user: Uuid, session: &Value) -> Reply {
    patch(api, user, session, &json!({"finished": true})).await
}

/// Walks a started session to the end and finishes it (`200`); the finished session.
pub async fn finish_all(api: &Api, user: Uuid, session: &Value) -> Value {
    walk_to_wrap_up(api, user, session).await;
    let reply = finish(api, user, session).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// A review: answers `total` exercises, `right_ones` of them rightly, and finishes. The finished
/// session.
pub async fn run_review(api: &Api, user: Uuid, right_ones: usize, total: usize) -> Value {
    let session = begin(api, user, "review").await;
    for (index, (exercise_id, kind)) in exercises(&session).iter().take(total).enumerate() {
        if index < right_ones {
            answer_right(api, user, &session, exercise_id).await;
        } else {
            let reply = answer(api, user, &session, exercise_id, &wrong(kind)).await;
            assert_eq!(reply.status, 200, "{}", reply.text());
        }
    }
    walk_to_wrap_up(api, user, &session).await;
    let reply = finish(api, user, &session).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// The stored standing of a learner on [`TOPIC`]: level, stage and next review.
pub async fn standing(api: &Api, user: Uuid) -> Option<(String, i16, Option<OffsetDateTime>)> {
    sqlx::query_as(
        "SELECT level, review_stage, next_review_at FROM grammar_mastery \
         WHERE user_id = $1 AND topic_code = $2",
    )
    .bind(user)
    .bind(TOPIC)
    .fetch_optional(&api.db.pool)
    .await
    .unwrap()
}

/// Puts the clock at the moment the topic is due (or leaves it, when that is already past).
pub async fn go_to_due(api: &Api, user: Uuid) {
    let (_, _, due) = standing(api, user).await.unwrap();
    let due = due.unwrap();
    if due > api.now() {
        api.clock.set(due);
    }
}

pub async fn count(api: &Api, sql: &'static str, user: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(user)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

/// A problem body without the trace id, to compare two answers.
pub fn plain(reply: &Reply) -> Value {
    let mut body = reply.json();
    body.as_object_mut().unwrap().remove("trace_id");
    body
}
