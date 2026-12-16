#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use content::domain::tree::{Sentence, Transcript, TranscriptSource};
use support::{Api, Caller, SeedTest, TreeSpec, get, listening_content};
use tracing_subscriber::fmt::MakeWriter;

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
async fn f07_r05_the_log_holds_no_word_text_or_link() {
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
    let gone = api.db.insert_audio_file(owner.user_id, "gone.wav").await;
    let mut content = listening_content(&spec, &[(1, file), (2, gone)]);
    content.transcripts = [1, 2]
        .map(|part| Transcript {
            part,
            source: TranscriptSource::Book,
            revision: 1,
            sentences: vec![Sentence {
                text: "SECRETSENTENCE says secretword".to_owned(),
                speaker: None,
                start_ms: Some(1_000),
                end_ms: Some(2_000),
                underlined: false,
                words: Vec::new(),
            }],
        })
        .to_vec();
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("SECRETTITLE", &spec),
            &content,
            vec![(1, file), (2, gone)],
        )
        .await;
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner.user_id, seeded.version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for sql in [
        "UPDATE tests SET state = 'complete' WHERE id = $1",
        "UPDATE files SET deleted_at = now() WHERE id = $1",
    ] {
        let id = if sql.contains("files") {
            gone
        } else {
            seeded.test_id
        };
        sqlx::query(sql)
            .bind(id)
            .execute(&api.db.pool)
            .await
            .unwrap();
    }
    buffer.0.lock().unwrap().clear();

    let path = format!(
        "/internal/v1/transcripts/search?user_id={}&word=secretword",
        owner.user_id
    );
    let reply = api.send(api.as_service(get(&path), "learning")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(reply.text().contains("SECRETSENTENCE"));
    assert!(reply.text().contains("memory://get/"));
    let refused = api
        .send(api.as_service(
            get("/internal/v1/transcripts/search?word=secretword"),
            "learning",
        ))
        .await;
    assert_eq!(refused.status, 422);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).into_owned();
    assert!(
        log.contains("a section names an audio file that is gone"),
        "{log}"
    );
    for secret in [
        "SECRETSENTENCE",
        "secretword",
        "SECRETTITLE",
        "memory://",
        "uploads/",
    ] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
