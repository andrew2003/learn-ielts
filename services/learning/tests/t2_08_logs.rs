#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::content::AudioState;
use learning::content::fake::FakeContent;
use learning::practice::Evidence;
use serde_json::json;
use support::{Api, attempt_detail, detail_question};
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

fn key() -> String {
    Uuid::now_v7().to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f09_r01_new_calls_log_no_answers_and_f03_r04_no_lessons() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut wrong = detail_question(1, false, json!("SECRETGIVEN"), &["SECRETKEY"]);
    wrong.evidence = Some(Evidence {
        text: "SECRETEVIDENCE sentence about the library".to_owned(),
        start_ms: Some(1),
        end_ms: Some(2),
    });
    api.content.add_candidate(
        user,
        FakeContent::lesson(1, "SECRETLESSON", AudioState::Ready),
    );
    let right = detail_question(2, true, json!("SECRETRIGHT"), &["SECRETRIGHT"]);
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], vec![wrong, right], api.now());
    buffer.0.lock().unwrap().clear();

    api.receive(&detail, false).await;
    let report = api.sweep().await;
    assert_eq!(report.applied, 1);
    api.clock.advance(1);

    let question = detail.questions[0].question_id;
    let diagnoses = format!(
        "/api/v1/attempts/{}/diagnoses/{question}",
        detail.attempt_id
    );
    assert_eq!(
        api.get_as(
            user,
            &format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id)
        )
        .await
        .status,
        200
    );
    assert_eq!(api.get_as(user, &diagnoses).await.status, 200);
    let suggestion = api
        .post_as(
            user,
            &format!("{diagnoses}/suggestion"),
            &json!({
                "user_answer": "SECRETTYPED", "replays": 2, "speed": 1.0,
                "keyword_checks": [], "blank_reason": null, "guessed": false
            }),
            Some(&key()),
        )
        .await;
    assert_eq!(suggestion.status, 200, "{}", suggestion.text());
    let saved = api
        .post_as(
            user,
            &diagnoses,
            &json!({
                "op_id": Uuid::now_v7(), "user_answer": "SECRETTYPED", "replays": 2,
                "speed": 1.0, "keyword_checks": [], "blank_reason": null, "guessed": false,
                "final_cause": "NOT_HEARD", "duration_ms": 1000
            }),
            Some(&key()),
        )
        .await;
    assert_eq!(saved.status, 201, "{}", saved.text());

    let listed = api.get_as(user, "/api/v1/error-patterns?tab=all").await;
    assert_eq!(listed.status, 200);
    let pattern = listed.json()["items"][0]["id"].as_str().unwrap().to_owned();
    let found = api
        .get_as(user, &format!("/api/v1/error-patterns/{pattern}"))
        .await;
    assert_eq!(found.status, 200);
    assert!(found.text().contains("SECRETGIVEN"));
    let error = found.json()["items"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        api.patch_as(
            user,
            &format!("/api/v1/errors/{error}"),
            &json!({"cause": "CARELESS"}),
            Some(&key())
        )
        .await
        .status,
        200
    );
    assert_eq!(
        api.post_as(
            user,
            &format!("/api/v1/errors/{error}/dispute"),
            &json!({}),
            Some(&key())
        )
        .await
        .status,
        200
    );
    assert_eq!(
        api.get_as(user, "/api/v1/errors/stats?range=7d")
            .await
            .status,
        200
    );
    assert_eq!(
        api.get_as(user, "/api/v1/listening/level").await.status,
        200
    );
    assert_eq!(
        api.get_as(user, "/api/v1/listening/suggested").await.status,
        200
    );
    // A call that fails: the practice detail is not there.
    let other = attempt_detail(
        user,
        Uuid::now_v7(),
        1,
        &[],
        vec![detail_question(
            1,
            false,
            json!("SECRETGIVEN"),
            &["SECRETKEY"],
        )],
        api.now(),
    );
    api.receive(&other, false).await;
    api.practice.fail_detail(
        other.attempt_id,
        1,
        learning::practice::DetailError::Unavailable,
    );
    api.sweep().await;

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).into_owned();
    for secret in [
        "SECRETGIVEN",
        "SECRETKEY",
        "SECRETEVIDENCE",
        "SECRETRIGHT",
        "SECRETTYPED",
        "SECRETLESSON",
        &user.to_string(),
    ] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
