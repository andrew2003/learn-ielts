#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process. What a
//! learner types, the accepted answers and the comments of the AI stay out of the log.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::ai_media::AiMediaError;
use learning::ai_media::fake::FeedbackBehaviour;
use learning::grammar::feedback::Output;
use serde_json::json;
use support::Api;
use support::grammar_files::{self as files, Content};
use support::grammar_sessions::{
    EIGHT_AND_FOUR, TOPIC, answer, begin, exercises, finish_all, get, hold, key, publish,
    run_review,
};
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
async fn f08_r01_logs_hold_no_learner_text() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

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
                "vi": format!("secretexplanation{index}"),
                "en": format!("secretexplanation{index}"),
            });
            if exercise["kind"] == "rewrite" {
                exercise["accepted"] = json!(["secretkey one."]);
            }
        }
    });
    publish(&api, &content, &[TOPIC], 1).await;
    hold(&api, TOPIC, &[9, 10, 11, 12]).await;
    let user = Uuid::now_v7();
    buffer.0.lock().unwrap().clear();

    let session = begin(&api, user, "lesson").await;
    for (exercise, _) in exercises(&session)
        .iter()
        .filter(|(_, kind)| kind != "own_sentence")
    {
        let reply = answer(&api, user, &session, exercise, &json!("secretanswer")).await;
        assert_eq!(reply.status, 200);
    }
    let own = exercises(&session)
        .into_iter()
        .find(|(_, kind)| kind == "own_sentence")
        .unwrap()
        .0;
    api.ai_media
        .behave_feedback(FeedbackBehaviour::Create(AiMediaError::Unavailable));
    let sent = answer(
        &api,
        user,
        &session,
        &own,
        &json!("A secretsentence in secretroom."),
    )
    .await;
    assert_eq!(sent.status, 202);
    api.ai_media
        .behave_feedback(FeedbackBehaviour::Done(Output {
            needs_check: false,
            issues: vec![json!({
                "quote": "secretsentence",
                "error_code": "ART-01",
                "correction": "secretcorrection",
                "explanation": {"vi": "secretcomment", "en": "secretcomment"},
            })],
        }));
    let read = get(&api, user, &session).await;
    assert_eq!(read.status, 200);
    assert!(read.text().contains("secretcomment"));
    let id = sent.json()["answer_id"].as_str().unwrap().to_owned();
    let dispute = format!("/api/v1/grammar/answers/{id}/dispute");
    assert_eq!(
        api.post_as(user, &dispute, &json!({}), Some(&key()))
            .await
            .status,
        204
    );
    finish_all(&api, user, &session).await;
    run_review(&api, user, 4, 8).await;

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(log.contains("grammar session started"));
    assert!(log.contains("grammar session finished"));
    assert!(!log.contains("secret"), "the log holds learner text");
}
