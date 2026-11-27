#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process to count the
//! statements of one call.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use content::domain::tree::Evidence;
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
async fn f02_r10_answers_evidence_is_one_query_set() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec {
        audio_parts: vec![],
        ..TreeSpec::default()
    };
    let mut tree = listening_content(&spec, &[]);
    for group in &mut tree.groups {
        for question in &mut group.questions {
            question.evidence = Some(Evidence {
                text: format!("sentence {}", question.number),
                start_ms: Some(1_000),
                end_ms: Some(2_000),
                align_score: None,
                page_number: None,
                bbox: None,
                sentence_seqs: Vec::new(),
            });
        }
    }
    let seeded = api
        .seed_content(owner.user_id, &SeedTest::new("Count", &spec), &tree, vec![])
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

    buffer.0.lock().unwrap().clear();
    let path = format!(
        "/internal/v1/versions/{}/answers?user_id={}",
        seeded.version_id, owner.user_id
    );
    let reply = api.send(api.as_service(get(&path), "practice")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let items = reply.json()["items"].as_array().unwrap().len();
    assert_eq!(items, 40);
    let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    for table in ["question_evidence", "section_audio", "audio_edits"] {
        let count = log.matches(&format!("FROM {table}")).count();
        assert_eq!(count, 1, "{table}: {log}");
    }
}
