#![cfg(test)]

mod support;

use std::collections::HashMap;
use std::path::PathBuf;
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
    let mut args = vec![
        "--user-id".to_owned(),
        user.to_string(),
        "--fixture-dir".to_owned(),
        fixture_dir().to_string_lossy().into_owned(),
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
