#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use content::domain::tree::Embed;
use serde_json::json;
use support::{Api, Caller, SeedTest, TreeSpec, listening_content, patch};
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
async fn f01_r24_pasted_text_is_not_logged() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec {
        audio_parts: vec![2],
        ..TreeSpec::default()
    };
    let file = api.db.insert_audio_file(owner.user_id, "part.wav").await;
    let mut content = listening_content(&spec, &[(2, file)]);
    content.embeds = vec![Embed {
        part: 1,
        provider: "youtube".to_owned(),
        video_id: "dQw4w9WgXcQ".to_owned(),
    }];
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Logs", &spec),
            &content,
            vec![(2, file)],
        )
        .await;
    let section: Uuid = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(seeded.test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    buffer.0.lock().unwrap().clear();

    let path = format!("/api/v1/sections/{section}/transcript");
    for (if_match, text) in [
        ("W/\"0\"", "SECRETPASTE one. two."),
        ("W/\"99\"", "SECRETSTALE"),
    ] {
        let reply = api
            .send(
                api.as_user(
                    patch(&path)
                        .header("If-Match", if_match)
                        .header("Idempotency-Key", &Uuid::now_v7().to_string())
                        .json(
                            &json!({"ops": [{"op": "paste_transcript", "part": 1, "text": text}]}),
                        ),
                    owner,
                ),
            )
            .await;
        assert!(
            reply.status == 200 || reply.status == 412,
            "{}",
            reply.text()
        );
    }
    let refused = api
        .send(api.as_user(
            patch(&path)
                .header("If-Match", "W/\"0\"")
                .header("Idempotency-Key", &Uuid::now_v7().to_string())
                .json(&json!({"ops": [{"op": "paste_transcript", "part": 2, "text": "SECRETWRONGPART"}]})),
            owner,
        ))
        .await;
    assert_eq!(
        refused.status, 412,
        "the revision moved on after the first paste"
    );
    let logged = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_string();
    assert!(!logged.contains("SECRET"), "{logged}");
}
