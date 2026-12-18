//! Part 1 of the grammar sessions: the lesson, start and resume, steps, and what a session never
//! shows (F08-R01, F08-R02).

#![cfg(test)]

use std::collections::BTreeSet;

use common::events::UuidV7Generator;
use learning::grammar::loader;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::Api;
use crate::support::grammar_files::{self as files, Content};
use crate::support::grammar_sessions::{
    EIGHT_AND_FOUR, OTHER, TOPIC, begin, course, eight, exercises, finish, finish_all, get, hold,
    key, next_version, patch, plain, publish, right, start, start_topic, step, stored,
};

const LESSON: &str = "/api/v1/grammar/topics/GR-2-04/lesson";

fn keys_of(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

#[tokio::test]
async fn f08_r01_lesson_has_only_contract_fields_and_no_licence() {
    let api = Api::new().await;
    let content = Content::standard(&[TOPIC, OTHER]);
    publish(&api, &content, &[TOPIC], 1).await;
    let user = Uuid::now_v7();

    let reply = api.get_as(user, LESSON).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let lesson = reply.json();
    assert_eq!(
        keys_of(&lesson),
        names(&[
            "common_mistakes",
            "examples",
            "level",
            "origin",
            "rule",
            "sources",
            "title",
            "topic_code",
            "use_task",
            "version"
        ])
    );
    assert_eq!(lesson["topic_code"], TOPIC);
    assert_eq!(lesson["version"], 1);
    assert_eq!(lesson["level"], 2);
    assert_eq!(lesson["origin"], "ai_checked");
    let examples = lesson["examples"].as_array().unwrap();
    assert_eq!(examples.len(), 3);
    for example in examples {
        assert_eq!(
            keys_of(example),
            names(&["from_your_work", "sentence", "translation_vi"])
        );
        assert_eq!(example["from_your_work"], false);
    }
    assert_eq!(examples[0]["sentence"], "She works.");
    for mistake in lesson["common_mistakes"].as_array().unwrap() {
        assert_eq!(keys_of(mistake), names(&["note", "right", "wrong"]));
    }
    for source in lesson["sources"].as_array().unwrap() {
        assert_eq!(keys_of(source), names(&["title", "url"]));
    }
    assert!(!reply.text().contains("licence"));
    assert!(!reply.text().contains("exercises"));

    for path in [
        "/api/v1/grammar/topics/GR-2-05/lesson",
        "/api/v1/grammar/topics/GR-2-09/lesson",
        "/api/v1/grammar/topics/not-a-code/lesson",
        "/api/v1/grammar/topics/GR-9-01/lesson",
    ] {
        let reply = api.get_as(user, path).await;
        assert_eq!(reply.status, 404, "{path}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f08_r01_start_creates_then_resumes_the_same_session() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();

    let first = start(&api, user, "lesson").await;
    assert_eq!(first.status, 201, "{}", first.text());
    let session = first.json();
    assert_eq!(session["step"], "examples");
    assert_eq!(session["state"], "open");
    assert_eq!(session["mode"], "lesson");
    assert_eq!(session["lesson_version"], 1);
    assert_eq!(session["summary"], Value::Null);
    assert_eq!(session["answers"], json!([]));
    let kinds = exercises(&session);
    assert_eq!(kinds.len(), 10);
    assert!(kinds[..8].iter().all(|(_, kind)| kind != "own_sentence"));
    assert!(kinds[8..].iter().all(|(_, kind)| kind == "own_sentence"));

    let again = start(&api, user, "lesson").await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json()["session_id"], session["session_id"]);

    assert_eq!(step(&api, user, &session, "practice").await.status, 422);
    assert_eq!(step(&api, user, &session, "rule").await.status, 200);
    assert_eq!(step(&api, user, &session, "practice").await.status, 200);
    for (exercise_id, _) in kinds.iter().take(2) {
        let value = right(&api, exercise_id).await;
        let reply =
            crate::support::grammar_sessions::answer(&api, user, &session, exercise_id, &value)
                .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    let resumed = start(&api, user, "lesson").await;
    assert_eq!(resumed.status, 200);
    let resumed = resumed.json();
    assert_eq!(resumed["session_id"], session["session_id"]);
    assert_eq!(resumed["step"], "practice");
    assert_eq!(resumed["answers"].as_array().unwrap().len(), 2);

    let other = Uuid::now_v7();
    let (one, two) = tokio::join!(start(&api, other, "lesson"), start(&api, other, "lesson"));
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 201]);
    assert_eq!(one.json()["session_id"], two.json()["session_id"]);
    let sessions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_sessions WHERE user_id = $1")
            .bind(other)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(sessions, 1);
}

#[tokio::test]
async fn f08_r01_a_new_version_does_not_change_an_open_session() {
    let api = Api::new().await;
    let content = course(&api, &EIGHT_AND_FOUR).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let before: BTreeSet<String> = exercises(&session).into_iter().map(|(id, _)| id).collect();

    next_version(&api, &content, TOPIC, |lesson| {
        for exercise in lesson["exercises"].as_array_mut().unwrap() {
            let text = format!(
                "Version two. {}",
                exercise["instruction"]["en"].as_str().unwrap()
            );
            exercise["instruction"]["en"] = json!(text);
        }
    })
    .await;
    let lesson = api.get_as(user, LESSON).await.json();
    assert_eq!(lesson["version"], 2);

    let reread = get(&api, user, &session).await;
    assert_eq!(reread.status, 200);
    let reread = reread.json();
    assert_eq!(reread["lesson_version"], 1);
    let after: BTreeSet<String> = exercises(&reread).into_iter().map(|(id, _)| id).collect();
    assert_eq!(before, after);
    let (first, _) = exercises(&reread)[0].clone();
    let value = right(&api, &first).await;
    let answered =
        crate::support::grammar_sessions::answer(&api, user, &reread, &first, &value).await;
    assert_eq!(answered.status, 200, "{}", answered.text());

    finish_all(&api, user, &session).await;
    let next = begin(&api, user, "lesson").await;
    assert_eq!(next["lesson_version"], 2);
    let fresh: BTreeSet<String> = exercises(&next).into_iter().map(|(id, _)| id).collect();
    assert!(fresh.is_disjoint(&before));
}

#[tokio::test]
async fn f08_r01_no_key_leaves_before_the_answer() {
    let api = Api::new().await;
    let content = Content::standard(&[TOPIC]);
    content.edit(&format!("topics/{TOPIC}.json"), |lesson| {
        lesson["exercises"] = files::exercises(TOPIC, &EIGHT_AND_FOUR);
        for (index, exercise) in lesson["exercises"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            exercise["explanation"] = json!({
                "vi": format!("SECRETEXPVI{index}"),
                "en": format!("SECRETEXPEN{index}"),
            });
            let kind = exercise["kind"].as_str().unwrap().to_owned();
            if matches!(
                kind.as_str(),
                "fill_blank" | "verb_form" | "fix_error" | "combine" | "rewrite"
            ) {
                exercise["accepted"] = json!([format!("SECRETACC{index}")]);
            }
        }
    });
    publish(&api, &content, &[TOPIC], 1).await;
    let user = Uuid::now_v7();

    let started = start(&api, user, "lesson").await;
    let session = started.json();
    let mut raw = vec![started.text()];
    raw.push(get(&api, user, &session).await.text());
    raw.push(step(&api, user, &session, "rule").await.text());
    let hashes: Vec<String> = sqlx::query_scalar("SELECT content_hash FROM grammar_exercises")
        .fetch_all(&api.db.pool)
        .await
        .unwrap();
    assert!(hashes.len() >= 12);
    for text in &raw {
        for word in ["SECRET", "SVA-01", "WOR-01", "CLA-01"] {
            assert!(!text.contains(word), "{word} left in {text}");
        }
        for hash in &hashes {
            assert!(!text.contains(hash.as_str()));
        }
        for member in [
            "accepted",
            "distractors",
            "explanation",
            "content_hash",
            "error_code",
            "source_ref",
            "The water in this river is cold",
        ] {
            assert!(!text.contains(member), "{member} left in {text}");
        }
    }

    let (exercise_id, kind) = exercises(&session)
        .into_iter()
        .find(|(_, kind)| kind == "rewrite")
        .unwrap();
    assert_eq!(kind, "rewrite");
    let answer =
        crate::support::grammar_sessions::answer_right(&api, user, &session, &exercise_id).await;
    assert!(
        answer["accepted"][0]
            .as_str()
            .unwrap()
            .starts_with("SECRETACC")
    );
    assert!(
        answer["explanation"]["en"]
            .as_str()
            .unwrap()
            .starts_with("SECRETEXPEN")
    );
    let reread = get(&api, user, &session).await.text();
    assert!(reread.contains("SECRETACC"));
    let (_, content) = stored(&api, &exercise_id).await;
    assert!(
        content["accepted"][0]
            .as_str()
            .unwrap()
            .starts_with("SECRETACC")
    );
}

#[tokio::test]
async fn f08_r01_options_and_pieces_are_shuffled_and_stable() {
    let api = Api::new().await;
    eight(&api).await;
    let mut firsts = BTreeSet::new();
    let mut piece_orders = BTreeSet::new();
    let mut checked = 0;
    for _ in 0..20 {
        let user = Uuid::now_v7();
        let session = begin(&api, user, "lesson").await;
        for exercise in session["exercises"].as_array().unwrap() {
            let kind = exercise["kind"].as_str().unwrap();
            let options: Vec<String> = serde_json::from_value(exercise["options"].clone()).unwrap();
            let pieces: Vec<String> = serde_json::from_value(exercise["pieces"].clone()).unwrap();
            match kind {
                "choose_answer" => {
                    let mut sorted = options.clone();
                    sorted.sort();
                    assert_eq!(sorted, ["go", "goes", "going"]);
                    firsts.insert(options[0].clone());
                    assert!(pieces.is_empty());
                    checked += 1;
                }
                "reorder" => {
                    let mut sorted = pieces.clone();
                    sorted.sort();
                    assert_eq!(sorted, ["cold", "in this river", "is", "the water"]);
                    assert_ne!(pieces, ["the water", "in this river", "is", "cold"]);
                    assert!(options.is_empty());
                    piece_orders.insert(pieces);
                    checked += 1;
                }
                _ => {
                    assert!(options.is_empty() && pieces.is_empty(), "{kind}");
                }
            }
        }
        let once = get(&api, user, &session).await.json();
        let twice = get(&api, user, &session).await.json();
        assert_eq!(once["exercises"], session["exercises"]);
        assert_eq!(twice["exercises"], session["exercises"]);
    }
    assert!(checked >= 60);
    assert!(
        firsts.len() >= 2,
        "the accepted option is always first: {firsts:?}"
    );
    assert!(piece_orders.len() >= 2);
}

#[tokio::test]
async fn f08_r01_session_of_another_learner_is_a_404() {
    let api = Api::new().await;
    eight(&api).await;
    let (owner, stranger) = (Uuid::now_v7(), Uuid::now_v7());
    let session = begin(&api, owner, "lesson").await;
    let (exercise_id, _) = exercises(&session)[0].clone();
    let value = right(&api, &exercise_id).await;
    let mine =
        crate::support::grammar_sessions::answer(&api, owner, &session, &exercise_id, &value)
            .await
            .json();
    let ghost = json!({"session_id": Uuid::now_v7().to_string()});

    let read = get(&api, stranger, &session).await;
    let unknown_read = get(&api, stranger, &ghost).await;
    assert_eq!(read.status, 404);
    assert_eq!(plain(&read), plain(&unknown_read));
    let moved = step(&api, stranger, &session, "rule").await;
    let unknown_move = step(&api, stranger, &ghost, "rule").await;
    assert_eq!(moved.status, 404);
    assert_eq!(plain(&moved), plain(&unknown_move));
    let answered =
        crate::support::grammar_sessions::answer(&api, stranger, &session, &exercise_id, &value)
            .await;
    let unknown_answer =
        crate::support::grammar_sessions::answer(&api, stranger, &ghost, &exercise_id, &value)
            .await;
    assert_eq!(answered.status, 404);
    assert_eq!(plain(&answered), plain(&unknown_answer));
    let dispute = format!(
        "/api/v1/grammar/answers/{}/dispute",
        mine["answer_id"].as_str().unwrap()
    );
    let disputed = api
        .post_as(stranger, &dispute, &json!({}), Some(&key()))
        .await;
    let nowhere = format!("/api/v1/grammar/answers/{}/dispute", Uuid::now_v7());
    let unknown_dispute = api
        .post_as(stranger, &nowhere, &json!({}), Some(&key()))
        .await;
    assert_eq!(disputed.status, 404);
    assert_eq!(plain(&disputed), plain(&unknown_dispute));
    let malformed = api
        .get_as(stranger, "/api/v1/grammar/sessions/not-a-uuid")
        .await;
    assert_eq!(malformed.status, 404);

    let after = get(&api, owner, &session).await.json();
    assert_eq!(after["step"], "examples");
    assert_eq!(after["answers"].as_array().unwrap().len(), 1);
    assert_eq!(after["answers"][0]["disputed"], false);
}

fn field_error(reply: &crate::support::Reply, field: &str, code: &str) {
    assert_eq!(reply.status, 422, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["code"], "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["field"], field, "{body}");
    assert_eq!(body["errors"][0]["code"], code, "{body}");
}

#[tokio::test]
async fn f08_r01_step_rules() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;

    field_error(
        &step(&api, user, &session, "practice").await,
        "step",
        "INVALID_STEP",
    );
    assert_eq!(step(&api, user, &session, "rule").await.status, 200);
    assert_eq!(step(&api, user, &session, "rule").await.status, 200);
    field_error(
        &step(&api, user, &session, "wrap_up").await,
        "step",
        "INVALID_STEP",
    );
    assert_eq!(step(&api, user, &session, "practice").await.status, 200);
    assert_eq!(step(&api, user, &session, "use").await.status, 200);
    let back = step(&api, user, &session, "examples").await;
    assert_eq!(back.status, 200);
    assert_eq!(back.json()["step"], "examples");
    assert_eq!(get(&api, user, &session).await.json()["step"], "examples");
    for body in [
        json!({}),
        json!({"other": 1}),
        json!({"step": "jump"}),
        json!({"finished": false}),
    ] {
        let reply = patch(&api, user, &session, &body).await;
        assert_eq!(reply.status, 422, "{body}");
    }
    let early = finish(&api, user, &session).await;
    field_error(&early, "finished", "STEP_NOT_REACHED");
    let still_open = get(&api, user, &session).await.json();
    assert_eq!(still_open["state"], "open");

    crate::support::grammar_sessions::walk_to_wrap_up(&api, user, &session).await;
    assert_eq!(finish(&api, user, &session).await.status, 200);
    let after = patch(&api, user, &session, &json!({"step": "rule"})).await;
    assert_eq!(after.status, 409);
    assert_eq!(after.code(), "SESSION_FINISHED");

    let review = begin(&api, user, "review").await;
    assert_eq!(review["step"], "practice");
    field_error(
        &step(&api, user, &review, "use").await,
        "step",
        "INVALID_STEP",
    );
    field_error(
        &step(&api, user, &review, "examples").await,
        "step",
        "INVALID_STEP",
    );
    assert_eq!(step(&api, user, &review, "practice").await.status, 200);
    assert_eq!(step(&api, user, &review, "wrap_up").await.status, 200);
    assert_eq!(step(&api, user, &review, "practice").await.status, 200);
}

#[tokio::test]
async fn f08_r01_not_enough_exercises_is_404() {
    let api = Api::new().await;
    course(&api, &EIGHT_AND_FOUR).await;
    hold(&api, TOPIC, &[6, 7, 8, 9, 10, 11, 12]).await;
    let user = Uuid::now_v7();
    let short = start(&api, user, "lesson").await;
    assert_eq!(short.status, 404);
    assert_eq!(short.code(), "NOT_ENOUGH_EXERCISES");

    sqlx::query(
        "UPDATE grammar_exercises SET state = 'active' WHERE topic_code = $1 AND source_ref = $2",
    )
    .bind(TOPIC)
    .bind(format!("{TOPIC}-E06"))
    .execute(&api.db.pool)
    .await
    .unwrap();
    let enough = start(&api, user, "lesson").await;
    assert_eq!(enough.status, 201, "{}", enough.text());
    let session = enough.json();
    let kinds = exercises(&session);
    assert_eq!(kinds.len(), 8);
    assert_eq!(
        kinds
            .iter()
            .filter(|(_, kind)| kind != "own_sentence")
            .count(),
        6
    );

    let nothing = start(&api, Uuid::now_v7(), "review").await;
    assert_eq!(nothing.status, 404);
    assert_eq!(nothing.code(), "NOT_FOUND");
}

#[tokio::test]
async fn f08_r01_idempotency_key_is_required_and_replays() {
    let api = Api::new().await;
    eight(&api).await;
    let user = Uuid::now_v7();
    let body = json!({"topic_code": TOPIC, "mode": "lesson"});

    let missing = api
        .post_as(user, "/api/v1/grammar/sessions", &body, None)
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.code(), "IDEMPOTENCY_KEY_REQUIRED");

    let one = key();
    let first = api
        .post_as(user, "/api/v1/grammar/sessions", &body, Some(&one))
        .await;
    let second = api
        .post_as(user, "/api/v1/grammar/sessions", &body, Some(&one))
        .await;
    assert_eq!(first.status, 201);
    assert_eq!(second.status, 201);
    assert_eq!(first.json(), second.json());
    assert_eq!(
        second.header("Idempotent-Replayed").as_deref(),
        Some("true")
    );
    let sessions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_sessions WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(sessions, 1);

    for bad in [
        json!({"topic_code": TOPIC, "mode": "game_reorder"}),
        json!({"topic_code": "GR-2-4", "mode": "lesson"}),
        json!({"topic_code": TOPIC}),
        json!({"topic_code": TOPIC, "mode": "lesson", "user_id": Uuid::now_v7()}),
    ] {
        let reply = api
            .post_as(user, "/api/v1/grammar/sessions", &bad, Some(&key()))
            .await;
        assert_eq!(reply.status, 422, "{bad}");
    }
    let unknown = start_topic(&api, user, "GR-2-99", "lesson").await;
    assert_eq!(unknown.status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f08_r02_loader_ignores_own_sentence_rows() {
    let api = Api::new().await;
    let content = course(&api, &EIGHT_AND_FOUR).await;
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    let (first, second) = tokio::join!(start(&api, one, "lesson"), start(&api, two, "lesson"));
    assert_eq!(first.status, 201, "{}", first.text());
    assert_eq!(second.status, 201, "{}", second.text());
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grammar_exercises WHERE kind = 'own_sentence' AND lesson_version = 1",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(rows, 2);
    let refs: Vec<String> = sqlx::query_scalar(
        "SELECT source_ref FROM grammar_exercises WHERE kind = 'own_sentence' ORDER BY source_ref",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(refs, ["USE-1", "USE-2"]);
    let pool_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grammar_exercises e WHERE e.kind = 'own_sentence' AND NOT EXISTS (\
         SELECT 1 FROM grammar_session_exercises s WHERE s.exercise_id = e.exercise_id)",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(pool_rows, 0);

    let folder = loader::check_folder(content.path()).unwrap_or_else(|found| panic!("{found:?}"));
    let again = loader::load(&api.db.pool, &folder, api.now(), &UuidV7Generator)
        .await
        .unwrap();
    assert_eq!(
        again.lines(),
        [
            "topics 1",
            "lessons new 0 unchanged 1 checked 0",
            "exercises new 0 unchanged 12"
        ]
    );
    let status = loader::status(&api.db.pool).await.unwrap();
    assert_eq!(status, ["GR-2-04 v1 published exercises=12 batch=test"]);
}
