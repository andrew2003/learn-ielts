#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no other
//! test can switch the capture off. Reading the classification material, applying a result and
//! storing a lesson may log ids and counts, never a sentence, a prompt or an answer.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use content::ai_media::JobResult;
use content::ai_media::fake::{Scripted, ScriptedAiMedia};
use content::domain::tree::{Sentence, Transcript, TranscriptSource};
use serde_json::json;
use support::{Api, Caller, SeedTest, TreeSpec, get, listening_content, post};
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
async fn f01_r10_classification_material_and_lessons_are_not_logged() {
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
    content.groups[0].questions[0].prompt = "SECRETPROMPT ____".to_owned();
    content.groups[0].instruction = "SECRETINSTRUCTION".to_owned();
    content.groups[0].questions[0].answers[0].accepted = vec!["SECRETANSWER".to_owned()];
    content.transcripts = vec![Transcript {
        part: 1,
        source: TranscriptSource::Book,
        revision: 1,
        sentences: vec![Sentence {
            text: "SECRETHEARD".to_owned(),
            speaker: None,
            start_ms: Some(1_000),
            end_ms: Some(2_000),
            underlined: false,
            words: Vec::new(),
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
    sqlx::query("UPDATE section_versions SET state = 'complete', locked_at = now() WHERE id = $1")
        .bind(seeded.version_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(seeded.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let ai = Arc::new(ScriptedAiMedia::new(|_| {
        Scripted::Done(JobResult {
            schema: "classify@1".to_owned(),
            output: Some(json!({"topic": {"value": "education", "confidence": 0.9}})),
            warnings: Vec::new(),
        })
    }));
    let job = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO classify_jobs (id, test_id, version_id, owner_id, job_id, state, created_at, asked_at) \
         VALUES ($1, $2, $3, $4, $5, 'waiting', now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(seeded.test_id)
    .bind(seeded.version_id)
    .bind(owner.user_id)
    .bind(job)
    .execute(&api.db.pool)
    .await
    .unwrap();
    buffer.0.lock().unwrap().clear();

    let path = format!(
        "/internal/v1/versions/{}/material?purpose=classify&skill=listening&job_id={job}",
        seeded.version_id
    );
    let reply = api.send(api.as_service(get(&path), "ai-media")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(
        reply.text().contains("SECRETHEARD"),
        "the body does carry the text"
    );
    let refused = api
        .send(api.as_service(
            get(&path.replace(&job.to_string(), &Uuid::now_v7().to_string())),
            "ai-media",
        ))
        .await;
    assert_eq!(refused.status, 404);

    api.driver_with(ai).drive_once().await.unwrap();

    let mut lesson: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/ai-lessons/lesson-1.json"
    ))
    .unwrap();
    lesson["sentences"][0]["text"] = json!("SECRETLESSON sentence.");
    lesson["groups"][0]["questions"][0]["answer"] = json!("SECRETKEY");
    let stored = api
        .send(api.as_service(
            post("/internal/v1/ai-sections").json(&json!({
                "user_id": owner.user_id, "job_id": Uuid::now_v7(), "lesson": lesson
            })),
            "ai-media",
        ))
        .await;
    assert!(
        stored.status == 201 || stored.status == 422,
        "{}",
        stored.text()
    );
    let mut broken = lesson.clone();
    broken["groups"][0]["questions"][0]["evidence"] = json!([999]);
    let refused = api
        .send(api.as_service(
            post("/internal/v1/ai-sections").json(&json!({
                "user_id": owner.user_id, "job_id": Uuid::now_v7(), "lesson": broken
            })),
            "ai-media",
        ))
        .await;
    assert_eq!(refused.status, 422);

    let logged = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_string();
    assert!(!logged.contains("SECRET"), "{logged}");
    assert!(
        logged.contains(&job.to_string()),
        "the job id is logged: {logged}"
    );
    assert!(
        logged.contains("classify"),
        "the purpose is logged: {logged}"
    );
}
