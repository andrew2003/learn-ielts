//! Listening lessons written by AI are stored as tests of the learner and picked by level
//! (F03-R04, F01-R20).
#![cfg(test)]

use crate::support;

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, post};
use uuid::Uuid;

const FIXTURES: [&str; 5] = [
    include_str!("../../../tests/fixtures/ai-lessons/lesson-1.json"),
    include_str!("../../../tests/fixtures/ai-lessons/lesson-2.json"),
    include_str!("../../../tests/fixtures/ai-lessons/lesson-3.json"),
    include_str!("../../../tests/fixtures/ai-lessons/lesson-4.json"),
    include_str!("../../../tests/fixtures/ai-lessons/lesson-5.json"),
];

fn lesson(index: usize) -> Value {
    serde_json::from_str(FIXTURES[index]).unwrap()
}

async fn ingest(api: &Api, issuer: &str, user: Uuid, job: Uuid, lesson: &Value) -> Reply {
    api.send(api.as_service(
        post("/internal/v1/ai-sections").json(&json!({
            "user_id": user, "job_id": job, "lesson": lesson
        })),
        issuer,
    ))
    .await
}

async fn candidates(api: &Api, issuer: &str, user: Uuid, query: &str) -> Reply {
    api.send(api.as_service(
        get(&format!(
            "/internal/v1/sections/candidates?user_id={user}&skill=listening{query}"
        )),
        issuer,
    ))
    .await
}

fn stored_ids(reply: &Reply) -> (Uuid, Uuid, Uuid) {
    let body = reply.json();
    let id = |name: &str| Uuid::parse_str(body[name].as_str().unwrap()).unwrap();
    (id("test_id"), id("section_id"), id("version_id"))
}

async fn counts(api: &Api) -> [i64; 5] {
    [
        api.db.count("SELECT count(*) FROM tests").await,
        api.db.count("SELECT count(*) FROM section_versions").await,
        api.db.count("SELECT count(*) FROM questions").await,
        api.db.count("SELECT count(*) FROM test_labels").await,
        api.db.count("SELECT count(*) FROM ai_lessons").await,
    ]
}

#[tokio::test]
async fn f03_r04_ai_lesson_is_written_as_a_complete_listening_test() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let lesson = lesson(1);
    let reply = ingest(&api, "ai-media", user.user_id, Uuid::now_v7(), &lesson).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let (test_id, section_id, version_id) = stored_ids(&reply);

    let body = api.get_test_as(user, test_id).await.json();
    assert_eq!(body["title"], "Getting a library card");
    assert_eq!(body["source"], "ai_made");
    assert_eq!(body["trust"], "unverified");
    assert_eq!(body["visibility"], "private");
    let labels = body["labels"].as_array().unwrap();
    assert!(labels.contains(&json!("ai_made")));
    assert!(!labels.contains(&json!("incomplete")));
    assert_eq!(body["classification"], "none");
    assert_eq!(
        body["topic"],
        json!({"value": "society_community", "source": "ai"})
    );
    let sections = body["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0]["id"], section_id.to_string());
    assert_eq!(sections[0]["skill"], "listening");
    assert_eq!(sections[0]["exam_allowed"], false);
    assert!(
        sections[0]["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("MISSING_AUDIO"))
    );
    assert_eq!(
        sections[0]["parts"],
        json!([{
            "part": 1,
            "context": {"value": "social_dialogue", "source": "ai"},
            "accent": {"value": "american", "source": "ai"}
        }])
    );
    assert_eq!(
        sections[0]["groups"][0]["question_type"],
        json!({"value": "form_completion", "source": "ai"})
    );
    let state: (String, bool) =
        sqlx::query_as("SELECT state, locked_at IS NOT NULL FROM section_versions WHERE id = $1")
            .bind(version_id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(state, ("complete".to_owned(), true));

    let sentences: Vec<(String, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT s.text, s.speaker, s.start_ms FROM transcripts t \
         JOIN transcript_sentences s ON s.transcript_id = t.id \
         WHERE t.section_version_id = $1 AND t.source = 'book' AND t.part = 1 ORDER BY s.seq",
    )
    .bind(version_id)
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    let wanted = lesson["sentences"].as_array().unwrap();
    assert_eq!(sentences.len(), wanted.len());
    for (stored, given) in sentences.iter().zip(wanted) {
        assert_eq!(stored.0, given["text"].as_str().unwrap());
        assert_eq!(stored.1.as_deref(), given["speaker"].as_str());
        assert_eq!(stored.2, None, "a lesson has no time marks");
    }
    let rows: Vec<(i32, String, String, Value, Vec<i32>, String)> = sqlx::query_as(
        "SELECT q.number, q.question_type, a.source, a.accepted, e.sentence_seqs, e.text \
         FROM questions q \
         JOIN answers a ON a.question_id = q.id AND a.superseded_at IS NULL \
         JOIN question_evidence e ON e.question_id = q.id \
         WHERE q.section_version_id = $1 ORDER BY q.number",
    )
    .bind(version_id)
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 5, "every question has an answer and evidence");
    let first = &lesson["groups"][0]["questions"][0];
    assert_eq!(rows[0].1, "form_completion");
    assert_eq!(rows[0].2, "original");
    assert_eq!(rows[0].3[0], first["answer"]);
    let seq = i32::try_from(first["evidence"][0].as_u64().unwrap()).unwrap() + 1;
    assert_eq!(rows[0].4, [seq]);
    assert_eq!(
        rows[0].5,
        wanted[usize::try_from(seq - 1).unwrap()]["text"]
            .as_str()
            .unwrap()
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM section_audio").await,
        0,
        "no audio is made here"
    );
    assert_eq!(api.event_count().await, 0, "no event for a lesson");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f03_r04_ai_lesson_is_written_once_per_job() {
    let api = Arc::new(Api::with_memory().await);
    let user = Caller::new();
    let job = Uuid::now_v7();
    let lesson = lesson(0);
    let first = ingest(&api, "learning", user.user_id, job, &lesson).await;
    assert_eq!(first.status, 201, "{}", first.text());
    let again = ingest(&api, "ai-media", user.user_id, job, &lesson).await;
    assert_eq!(again.status, 200);
    assert_eq!(stored_ids(&again), stored_ids(&first));

    let parallel = Uuid::now_v7();
    let mut handles = Vec::new();
    for _ in 0..8 {
        let (api, lesson) = (api.clone(), lesson.clone());
        handles.push(tokio::spawn(async move {
            let reply = ingest(&api, "ai-media", user.user_id, parallel, &lesson).await;
            (reply.status, stored_ids(&reply))
        }));
    }
    let mut statuses = Vec::new();
    let mut ids = BTreeSet::new();
    for handle in handles {
        let (status, found) = handle.await.unwrap();
        statuses.push(status);
        ids.insert(found);
    }
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 200, 200, 200, 200, 200, 200, 201]);
    assert_eq!(ids.len(), 1, "everybody got the same ids");
    assert_eq!(api.db.count("SELECT count(*) FROM ai_lessons").await, 2);
    assert_eq!(api.db.count("SELECT count(*) FROM tests").await, 2);

    let theirs = ingest(&api, "ai-media", Caller::new().user_id, job, &lesson).await;
    assert_eq!(theirs.status, 409, "a job is of one person");
}

#[tokio::test]
async fn f03_r04_bad_lessons_are_refused_whole() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let base = lesson(0);
    let mut cases: Vec<(&str, Value, &str)> = Vec::new();
    let mut with = |name: &'static str, field: &'static str, change: fn(&mut Value)| {
        let mut bad = base.clone();
        change(&mut bad);
        cases.push((name, bad, field));
    };
    with(
        "evidence out of range",
        "lesson.groups[0].questions[0].evidence[0]",
        |l| {
            l["groups"][0]["questions"][0]["evidence"] = json!([99]);
        },
    );
    with(
        "a gap in the numbers",
        "lesson.groups[0].questions[2].number",
        |l| {
            l["groups"][0]["questions"][2]["number"] = json!(4);
        },
    );
    with(
        "answer of 41 characters",
        "lesson.groups[0].questions[0].answer",
        |l| {
            l["groups"][0]["questions"][0]["answer"] = json!("x".repeat(41));
        },
    );
    with("a Reading type", "lesson.groups[0].type", |l| {
        l["groups"][0]["type"] = json!("true_false_not_given");
    });
    with("level 5", "lesson.level", |l| l["level"] = json!(5));
    with("unknown topic", "lesson.topic", |l| {
        l["topic"] = json!("sports")
    });
    with("extra member", "lesson.colour", |l| {
        l["colour"] = json!("red")
    });
    with("unknown speaker", "lesson.sentences[0].speaker", |l| {
        l["sentences"][0]["speaker"] = json!("Z");
    });
    with("no sentences", "lesson.sentences", |l| {
        l["sentences"] = json!([])
    });
    with("an off-list accent", "lesson.accent", |l| {
        l["accent"] = json!("martian")
    });
    for (name, bad, field) in &cases {
        let reply = ingest(&api, "ai-media", user.user_id, Uuid::now_v7(), bad).await;
        assert_eq!(reply.status, 422, "{name}: {}", reply.text());
        let errors = reply.json()["errors"].clone();
        assert!(
            errors
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["field"] == *field),
            "{name}: {errors}"
        );
        assert!(
            !reply.text().contains("Marcus"),
            "no lesson text in an error"
        );
    }
    let practice = ingest(&api, "practice", user.user_id, Uuid::now_v7(), &base).await;
    assert_eq!(practice.status, 403);
    let body_member = api
        .send(api.as_service(
            post("/internal/v1/ai-sections").json(&json!({
                "user_id": user.user_id, "job_id": Uuid::now_v7(), "lesson": base, "owner_id": user.user_id
            })),
            "ai-media",
        ))
        .await;
    assert_eq!(body_member.status, 422);
    let no_user = api
        .send(
            api.as_service(
                post("/internal/v1/ai-sections")
                    .json(&json!({"job_id": Uuid::now_v7(), "lesson": base})),
                "ai-media",
            ),
        )
        .await;
    assert_eq!(no_user.status, 422);
    let as_person = api
        .send(api.as_user(
            post("/internal/v1/ai-sections").json(&json!({
                "user_id": user.user_id, "job_id": Uuid::now_v7(), "lesson": base
            })),
            user,
        ))
        .await;
    assert_eq!(as_person.status, 401);
    assert_eq!(counts(&api).await, [0; 5], "nothing is half written");
}

#[tokio::test]
async fn f03_r04_candidates_follow_the_level_and_skip_done_lessons() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let mut made = Vec::new();
    for index in [0, 1, 2] {
        let reply = ingest(&api, "ai-media", a.user_id, Uuid::now_v7(), &lesson(index)).await;
        assert_eq!(reply.status, 201);
        made.push(stored_ids(&reply));
    }
    let theirs = ingest(&api, "ai-media", b.user_id, Uuid::now_v7(), &lesson(0)).await;
    assert_eq!(theirs.status, 201);

    let level_one = candidates(&api, "learning", a.user_id, "&level=1").await;
    assert_eq!(level_one.status, 200, "{}", level_one.text());
    let items = level_one.json()["items"].clone();
    let titles: Vec<String> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["test_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        titles,
        [made[0].0.to_string(), made[1].0.to_string()],
        "oldest first"
    );
    let first = &items[0];
    assert_eq!(first["source"], "ai_made");
    assert_eq!(first["level"], 1);
    assert_eq!(first["audio"], "missing");
    assert_eq!(first["topic"], "education");
    assert_eq!(first["context"], "social_dialogue");
    assert_eq!(first["accent"], "british");
    assert_eq!(first["section_id"], made[0].1.to_string());
    assert_eq!(first["version_id"], made[0].2.to_string());
    assert!(first["created_at"].is_string());

    api.mark_done(a.user_id, made[0].1, "listening").await;
    let after = candidates(&api, "learning", a.user_id, "&level=1")
        .await
        .json();
    assert_eq!(after["items"].as_array().unwrap().len(), 1);
    assert_eq!(after["items"][0]["test_id"], made[1].0.to_string());
    let two = candidates(&api, "learning", a.user_id, "&level=2")
        .await
        .json();
    assert_eq!(two["items"][0]["test_id"], made[2].0.to_string());
    let limited = candidates(&api, "learning", a.user_id, "&level=1&limit=1")
        .await
        .json();
    assert_eq!(limited["items"].as_array().unwrap().len(), 1);
    let ready = candidates(&api, "learning", a.user_id, "&level=1&audio=ready")
        .await
        .json();
    assert!(
        ready["items"].as_array().unwrap().is_empty(),
        "no lesson has audio yet"
    );
    let none = candidates(&api, "learning", a.user_id, "&level=3")
        .await
        .json();
    assert!(none["items"].as_array().unwrap().is_empty());

    let others = candidates(&api, "learning", b.user_id, "&level=1")
        .await
        .json();
    assert_eq!(others["items"].as_array().unwrap().len(), 1);
    assert_ne!(others["items"][0]["test_id"], made[1].0.to_string());

    for issuer in ["ai-media", "practice", "identity"] {
        assert_eq!(
            candidates(&api, issuer, a.user_id, "&level=1").await.status,
            403,
            "{issuer}"
        );
    }
    for query in [
        "&level=5",
        "&level=0",
        "&level=x",
        "&level=1&limit=21",
        "&level=1&audio=no",
    ] {
        assert_eq!(
            candidates(&api, "learning", a.user_id, query).await.status,
            422,
            "{query}"
        );
    }
    let no_level = candidates(&api, "learning", a.user_id, "").await;
    assert_eq!(no_level.status, 422);
    let reading = api
        .send(api.as_service(
            get(&format!(
                "/internal/v1/sections/candidates?user_id={}&skill=reading&level=1",
                a.user_id
            )),
            "learning",
        ))
        .await;
    assert_eq!(reading.status, 422);

    assert_eq!(api.delete_test_as(a, made[1].0).await.status, 204);
    let trashed = candidates(&api, "learning", a.user_id, "&level=1")
        .await
        .json();
    assert!(
        trashed["items"].as_array().unwrap().is_empty(),
        "a trashed lesson is not listed"
    );
}

#[tokio::test]
async fn f03_r04_a_lesson_with_audio_is_ready() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let reply = ingest(&api, "ai-media", user.user_id, Uuid::now_v7(), &lesson(0)).await;
    let (_, _, version) = stored_ids(&reply);
    let file = api.db.insert_audio_file(user.user_id, "part.wav").await;
    sqlx::query(
        "INSERT INTO section_audio (section_version_id, part, position, file_id, duration_ms) \
         VALUES ($1, 1, 1, $2, 60000)",
    )
    .bind(version)
    .bind(file)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let ready = candidates(&api, "learning", user.user_id, "&level=1&audio=ready")
        .await
        .json();
    assert_eq!(ready["items"].as_array().unwrap().len(), 1);
    assert_eq!(ready["items"][0]["audio"], "ready");
}

#[tokio::test]
async fn f01_r20_ai_made_is_not_an_official_test() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let spec = TreeSpec::default();
    let mut official = SeedTest::new("Cambridge 17", &spec);
    official.source_kind = "official";
    let official = api.seed_complete(user.user_id, &official).await.test_id;
    let upload = api
        .seed_complete(user.user_id, &SeedTest::new("My upload", &spec))
        .await
        .test_id;
    let reply = ingest(&api, "ai-media", user.user_id, Uuid::now_v7(), &lesson(0)).await;
    let (made, ..) = stored_ids(&reply);

    assert_eq!(
        Api::ids_of(&api.list_tests(user, "source=official").await),
        [official]
    );
    assert_eq!(
        Api::ids_of(&api.list_tests(user, "source=ai_made").await),
        [made]
    );
    assert_eq!(
        Api::ids_of(&api.list_tests(user, "source=user_upload").await),
        [upload]
    );
    let item = api.list_tests(user, "source=ai_made").await.json()["items"][0].clone();
    assert!(
        item["labels"]
            .as_array()
            .unwrap()
            .contains(&json!("ai_made"))
    );
    assert_eq!(item["trust"], "unverified");
    assert_eq!(
        api.get_test_as(user, made).await.json()["trust"],
        "unverified"
    );

    let refused = sqlx::query("UPDATE tests SET trust = 'official' WHERE id = $1")
        .bind(made)
        .execute(&api.db.pool)
        .await;
    assert!(
        refused.is_err(),
        "the database refuses an AI test marked official"
    );
    let stranger = Caller::new();
    assert_eq!(api.get_test_as(stranger, made).await.status, 404);
}

#[tokio::test]
async fn f03_r04_five_fixture_lessons_can_be_ingested() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let mut topics = BTreeSet::new();
    let mut levels = Vec::new();
    for index in 0..5 {
        let given = lesson(index);
        let reply = ingest(&api, "ai-media", user.user_id, Uuid::now_v7(), &given).await;
        assert_eq!(reply.status, 201, "lesson {index}: {}", reply.text());
        topics.insert(given["topic"].as_str().unwrap().to_owned());
        levels.push(given["level"].as_i64().unwrap());
        let (test_id, ..) = stored_ids(&reply);
        let body = api.get_test_as(user, test_id).await;
        assert_eq!(body.status, 200);
    }
    assert_eq!(topics.len(), 5);
    levels.sort_unstable();
    assert_eq!(levels, [1, 1, 2, 3, 4]);
    assert_eq!(api.db.count("SELECT count(*) FROM ai_lessons").await, 5);
}
