#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use content::domain::tree::{Sentence, Transcript, TranscriptSource, Word};
use serde_json::json;
use support::{Api, Caller, SeedTest, TreeSpec, get, listening_content, put};
use tracing_subscriber::fmt::MakeWriter;
use uuid::Uuid;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f10_new_calls_log_no_text() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec::default();
    let file = api.db.insert_audio_file(owner.user_id, "part.wav").await;
    let mut content = listening_content(&spec, &[(1, file)]);
    content.transcripts = vec![Transcript {
        part: 1,
        source: TranscriptSource::Book,
        revision: 1,
        sentences: vec![Sentence {
            text: "SECRETSENTENCE".to_owned(),
            speaker: None,
            start_ms: Some(1_000),
            end_ms: Some(2_000),
            underlined: false,
            words: vec![Word {
                text: "SECRETWORD".to_owned(),
                start_ms: 1_000,
                end_ms: 1_500,
                confidence: Some(0.5),
            }],
        }],
    }];
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Logs", &spec),
            &content,
            vec![(1, file)],
        )
        .await;
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner.user_id, seeded.version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(seeded.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let section: Uuid = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(seeded.test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let question: Uuid =
        sqlx::query_scalar("SELECT id FROM questions WHERE section_version_id = $1 AND number = 5")
            .bind(seeded.version_id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    buffer.0.lock().unwrap().clear();

    let transcript_path = |user: Uuid| {
        format!("/internal/v1/sections/{section}/transcript?user_id={user}&audio=true")
    };
    let own = api
        .send(api.as_service(get(&transcript_path(owner.user_id)), "learning"))
        .await;
    assert_eq!(own.status, 200, "{}", own.text());
    assert!(own.text().contains("SECRETSENTENCE"));
    assert!(own.text().contains("memory://get/"));
    let denied = api
        .send(api.as_service(get(&transcript_path(Uuid::now_v7())), "learning"))
        .await;
    assert_eq!(denied.status, 404);

    let body = json!({"accepted": ["SECRETANSWER"], "note": "SECRETNOTE"});
    let path = format!("/api/v1/questions/{question}/answer-override");
    let saved = api
        .send(api.as_user(put(&path).fresh_key().json(&body), owner))
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let refused = api
        .send(
            api.as_user(
                put(&path)
                    .fresh_key()
                    .json(&json!({"accepted": ["SECRETBAD", "secretbad"]})),
                owner,
            ),
        )
        .await;
    assert_eq!(refused.status, 422);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).into_owned();
    for secret in [
        "SECRETSENTENCE",
        "SECRETWORD",
        "SECRETANSWER",
        "SECRETNOTE",
        "SECRETBAD",
        "memory://",
        "uploads/",
    ] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
