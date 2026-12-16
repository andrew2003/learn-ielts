#![cfg(test)]

use crate::support;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use content::seed_cli::{EXIT_DONE, EXIT_FAILED, EXIT_REFUSED, run_with_store};
use content::store::objects::ObjectStore;
use serde_json::{Value, json};
use support::{Api, Caller, get};
use uuid::Uuid;

const LEAK: &str = "LEAK-1";

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ielts-ai-test-1")
}

/// Four tiny WAV files (two seconds each) in a folder of their own.
struct AudioDir(PathBuf);

impl AudioDir {
    fn new(parts: &[i32]) -> Self {
        let dir = std::env::temp_dir().join(format!("content-seed-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        for part in parts {
            let mut bytes = vec![0_u8; 44];
            bytes[0..4].copy_from_slice(b"RIFF");
            bytes[8..12].copy_from_slice(b"WAVE");
            bytes[28..32].copy_from_slice(&32_000_u32.to_le_bytes());
            bytes[40..44].copy_from_slice(&64_000_u32.to_le_bytes());
            bytes.extend(std::iter::repeat_n(u8::try_from(*part).unwrap(), 64_000));
            std::fs::write(dir.join(format!("t1_audio{part}.wav")), bytes).unwrap();
        }
        Self(dir)
    }
}

impl Drop for AudioDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn env_of(api: &Api, database_url: Option<&str>) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<&'static str, String> = HashMap::from([
        (
            "DATABASE_URL",
            database_url.map_or_else(|| api.db.url(), str::to_owned),
        ),
        ("S3_ENDPOINT", "http://127.0.0.1:9090".to_owned()),
        ("S3_BUCKET", "uploads".to_owned()),
        ("S3_SECRET_ACCESS_KEY", LEAK.to_owned()),
    ]);
    move |name| map.get(name).cloned()
}

struct Outcome {
    code: u8,
    out: String,
    err: String,
}

async fn seed(
    api: &Api,
    user: Uuid,
    audio: &AudioDir,
    database_url: Option<&str>,
    title: Option<&str>,
) -> Outcome {
    seed_from(api, user, &fixture_dir(), audio, database_url, title).await
}

async fn seed_from(
    api: &Api,
    user: Uuid,
    fixture: &Path,
    audio: &AudioDir,
    database_url: Option<&str>,
    title: Option<&str>,
) -> Outcome {
    let mut args = vec![
        "--user-id".to_owned(),
        user.to_string(),
        "--fixture-dir".to_owned(),
        fixture.to_string_lossy().into_owned(),
        "--audio-dir".to_owned(),
        audio.0.to_string_lossy().into_owned(),
    ];
    if let Some(title) = title {
        args.extend(["--title".to_owned(), title.to_owned()]);
    }
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let store: Arc<dyn ObjectStore> = api.state.objects.clone();
    let code = run_with_store(&args, &env_of(api, database_url), store, &mut out, &mut err).await;
    Outcome {
        code,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

fn test_id_of(outcome: &Outcome) -> Uuid {
    let line = outcome.out.trim();
    assert_eq!(outcome.out.lines().count(), 1, "{}", outcome.out);
    Uuid::parse_str(line.strip_prefix("test_id=").unwrap()).unwrap()
}

#[tokio::test]
async fn f01_r03_seed_creates_a_published_private_test_with_forty_questions() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let audio = AudioDir::new(&[1, 2, 3, 4]);
    let outcome = seed(&api, user.user_id, &audio, None, None).await;
    assert_eq!(outcome.code, EXIT_DONE, "{}", outcome.err);
    assert_eq!(outcome.err, "");
    let test_id = test_id_of(&outcome);

    let reply = api
        .send(api.as_user(get(&format!("/api/v1/tests/{test_id}")), user))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["title"], "AI-written test 1");
    assert_eq!(body["visibility"], "private");
    let sections = body["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0]["skill"], "listening");
    assert_eq!(sections[0]["exam_allowed"], true, "{body}");

    let (version_id, audio_parts, questions): (Uuid, i64, i64) = sqlx::query_as(
        "SELECT v.id, \
           (SELECT count(*) FROM section_audio a WHERE a.section_version_id = v.id), \
           (SELECT count(*) FROM questions q WHERE q.section_version_id = v.id) \
         FROM section_versions v JOIN sections s ON s.id = v.section_id WHERE s.test_id = $1",
    )
    .bind(test_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!((audio_parts, questions), (4, 40));

    let keys = api
        .send(api.as_service(
            get(&format!(
                "/internal/v1/versions/{version_id}/answers?user_id={}",
                user.user_id
            )),
            "practice",
        ))
        .await;
    assert_eq!(keys.status, 200, "{}", keys.text());
    let items = keys.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 40);
    let accepted = |number: i64| -> Value {
        items.iter().find(|item| item["number"] == number).unwrap()["accepted"].clone()
    };
    assert_eq!(accepted(2), json!(["watercolour", "watercolor"]));
    assert_eq!(accepted(11), json!(["B"]));
    let in_group: Vec<&Value> = items
        .iter()
        .filter(|item| !item["group"].is_null())
        .collect();
    assert_eq!(
        in_group.len(),
        4,
        "either-order groups: questions 19, 20, 39, 40"
    );
    assert_eq!(api.events("content.test.completed.v1").await.len(), 1);
}

#[tokio::test]
async fn f01_r19_seeded_test_is_private_to_its_user() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let audio = AudioDir::new(&[1, 2, 3, 4]);
    let outcome = seed(&api, a.user_id, &audio, None, None).await;
    let test_id = test_id_of(&outcome);
    let file_id: Uuid = sqlx::query_scalar("SELECT id FROM files WHERE owner_id = $1 LIMIT 1")
        .bind(a.user_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();

    let unknown = api
        .send(api.as_user(get(&format!("/api/v1/tests/{}", Uuid::now_v7())), b))
        .await;
    let theirs = api
        .send(api.as_user(get(&format!("/api/v1/tests/{test_id}")), b))
        .await;
    assert_eq!(theirs.status, 404);
    assert_eq!(unknown.status, 404);
    assert_eq!(theirs.without_trace(), unknown.without_trace());

    let page = api
        .send(api.as_user(get("/api/v1/tests?limit=100"), b))
        .await;
    assert_eq!(page.json()["items"], json!([]));

    let links = api
        .post_json(
            b,
            "/api/v1/media/links",
            &json!({"items": [{"type": "audio", "id": file_id}]}),
        )
        .await;
    assert_eq!(links.status, 404, "{}", links.text());
}

#[tokio::test]
async fn f01_r03_seed_refuses_a_database_that_is_not_local() {
    let api = Api::with_memory().await;
    let audio = AudioDir::new(&[1, 2, 3, 4]);
    let remote = "postgres://content:SECRET-PW@db.example.com:5432/x";
    let outcome = seed(&api, Uuid::now_v7(), &audio, Some(remote), None).await;
    assert_eq!(outcome.code, EXIT_REFUSED);
    assert_eq!(outcome.out, "");
    for secret in ["db.example.com", "SECRET-PW", LEAK, "postgres://"] {
        assert!(!outcome.err.contains(secret), "{}", outcome.err);
    }
    assert_eq!(api.db.count("SELECT count(*) FROM tests").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 0);
    assert!(api.memory.as_ref().unwrap().created_keys().is_empty());
}

#[tokio::test]
async fn f01_r03_seed_failure_leaves_no_test() {
    let api = Api::with_memory().await;
    let audio = AudioDir::new(&[1, 2, 4]);
    let outcome = seed(&api, Uuid::now_v7(), &audio, None, None).await;
    assert_eq!(outcome.code, EXIT_FAILED);
    assert_eq!(outcome.out, "");
    assert!(outcome.err.contains("t1_audio3.wav"), "{}", outcome.err);
    assert_eq!(api.db.count("SELECT count(*) FROM tests").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 0);
}

#[tokio::test]
async fn f01_r03_seed_twice_makes_two_tests() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let audio = AudioDir::new(&[1, 2, 3, 4]);
    let first = seed(&api, user.user_id, &audio, None, None).await;
    let second = seed(&api, user.user_id, &audio, None, Some("Second copy")).await;
    assert_eq!(
        (first.code, second.code),
        (EXIT_DONE, EXIT_DONE),
        "{}",
        second.err
    );
    assert_ne!(test_id_of(&first), test_id_of(&second));
    let page = api
        .send(api.as_user(get("/api/v1/tests?limit=100"), user))
        .await
        .json();
    let titles: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert!(titles.contains(&"Second copy") && titles.contains(&"AI-written test 1"));
}

#[tokio::test]
async fn f01_r03_seed_prints_no_secret() {
    let api = Api::with_memory().await;
    let audio = AudioDir::new(&[1, 2]);
    let outcome = seed(&api, Uuid::now_v7(), &audio, None, None).await;
    assert_eq!(outcome.code, EXIT_FAILED);
    let database_password = api.db.url();
    let password = database_password
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('@'))
        .and_then(|(userinfo, _)| userinfo.split_once(':'))
        .map(|(_, password)| password.to_owned())
        .unwrap();
    for text in [&outcome.out, &outcome.err] {
        assert!(!text.contains(LEAK), "{text}");
        assert!(!text.contains(&password), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
    }
}

/// A copy of the fixture whose question 1 names a sentence that does not exist.
struct BadFixture(PathBuf);

impl BadFixture {
    fn new(bad_id: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("content-seed-fixture-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["test.json", "transcripts.json"] {
            std::fs::copy(fixture_dir().join(name), dir.join(name)).unwrap();
        }
        let mut answers: Value =
            serde_json::from_slice(&std::fs::read(fixture_dir().join("answers.json")).unwrap())
                .unwrap();
        answers["answers"][0]["evidence_sentence_ids"] = json!([bad_id]);
        std::fs::write(dir.join("answers.json"), answers.to_string()).unwrap();
        Self(dir)
    }
}

impl Drop for BadFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn f03_r05_seeded_test_has_transcript_and_evidence() {
    let api = Api::with_memory().await;
    let (user, stranger) = (Caller::new(), Caller::new());
    let audio = AudioDir::new(&[1, 2, 3, 4]);
    let outcome = seed(&api, user.user_id, &audio, None, None).await;
    assert_eq!(outcome.code, EXIT_DONE, "{}", outcome.err);
    let test_id = test_id_of(&outcome);
    let (section_id, version_id): (Uuid, Uuid) = sqlx::query_as(
        "SELECT s.id, v.id FROM section_versions v JOIN sections s ON s.id = v.section_id \
         WHERE s.test_id = $1",
    )
    .bind(test_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();

    let path = format!("/api/v1/sections/{section_id}/transcript");
    let reply = api.send(api.as_user(get(&path), user)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let parts = reply.json()["parts"].as_array().unwrap().clone();
    assert_eq!(parts.len(), 4);
    for (part, count) in parts.iter().zip([22_usize, 19, 22, 18]) {
        assert_eq!(part["source"], "book");
        let sentences = part["sentences"].as_array().unwrap();
        assert_eq!(sentences.len(), count);
        let mut previous_end = 0;
        for sentence in sentences {
            let start = sentence["start_ms"].as_i64().unwrap();
            let end = sentence["end_ms"].as_i64().unwrap();
            assert!(previous_end <= start && start < end, "{sentence}");
            previous_end = end;
        }
        assert_eq!(previous_end, 2_000, "the last sentence ends with the file");
    }
    let speaker: String = sqlx::query_scalar(
        "SELECT speaker FROM transcript_sentences WHERE text LIKE 'Part 1.%' LIMIT 1",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(speaker, "narrator");

    let refused = api.send(api.as_user(get(&path), stranger)).await;
    assert_eq!(refused.status, 404, "{}", refused.text());

    let keys = api
        .send(api.as_service(
            get(&format!(
                "/internal/v1/versions/{version_id}/answers?user_id={}",
                user.user_id
            )),
            "practice",
        ))
        .await;
    let items = keys.json()["items"].as_array().unwrap().clone();
    let evidence = &items.iter().find(|item| item["number"] == 1).unwrap()["evidence"];
    assert!(
        evidence["text"].as_str().unwrap().contains("Fennimore"),
        "{evidence}"
    );
    assert!(
        evidence["start_ms"].as_i64().unwrap() < evidence["end_ms"].as_i64().unwrap(),
        "{evidence}"
    );
    assert!(
        items.iter().all(|item| !item["evidence"].is_null()),
        "every question has evidence"
    );
}

#[tokio::test]
async fn f03_r05_seed_refuses_unknown_evidence_sentence() {
    let api = Api::with_memory().await;
    let audio = AudioDir::new(&[1, 2, 3, 4]);
    // `p2s03` exists, but in part 2 and question 1 is in part 1.
    for bad_id in ["p1s99", "p2s03"] {
        let fixture = BadFixture::new(bad_id);
        let outcome = seed_from(&api, Uuid::now_v7(), &fixture.0, &audio, None, None).await;
        assert_eq!(outcome.code, EXIT_FAILED);
        assert_eq!(outcome.out, "");
        assert!(outcome.err.contains(bad_id), "{}", outcome.err);
    }
    assert_eq!(api.db.count("SELECT count(*) FROM tests").await, 0);
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 0);
    assert!(api.memory.as_ref().unwrap().created_keys().is_empty());
}
