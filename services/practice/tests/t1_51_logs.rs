#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use serde_json::json;
use sha2::{Digest, Sha256};
use support::{Api, Caller, op, question_ids};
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

const SECRET_ANSWER: &str = "SECRETANSWERTEXT";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t1_51_lease_token_is_never_stored_logged_or_returned_twice() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let caller = Caller::new();
    let created = api.open_exam(caller).await;
    let id = created["id"].as_str().unwrap().to_owned();
    let first_token = created["lease_token"].as_str().unwrap().to_owned();
    let questions = question_ids(&api, caller, &id).await;
    let saved = api
        .save(
            caller,
            &id,
            &first_token,
            &[op(&questions[0], 1, json!(SECRET_ANSWER), api.now())],
        )
        .await;
    assert_eq!(saved.status, 200);
    let claimed = api.claim(caller, &id, "Safari").await.json();
    let second_token = claimed["lease_token"].as_str().unwrap().to_owned();
    // A refused call is logged too: a lost lease and a database-side refusal.
    let lost = api
        .save(
            caller,
            &id,
            &first_token,
            &[op(&questions[1], 2, json!(SECRET_ANSWER), api.now())],
        )
        .await;
    assert_eq!(lost.status, 409);

    // Only the SHA-256 is in the row.
    let stored: Vec<u8> = sqlx::query_scalar("SELECT lease_hash FROM attempts")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(stored, Sha256::digest(second_token.as_bytes()).to_vec());

    // No token text anywhere in the database except the newest claim reply, which is kept so
    // that a lost answer can be asked for again with the same key.
    for (table, sql) in [
        ("attempts", "SELECT row_to_json(t)::text FROM attempts t"),
        (
            "attempt_transitions",
            "SELECT row_to_json(t)::text FROM attempt_transitions t",
        ),
        (
            "attempt_snapshots",
            "SELECT row_to_json(t)::text FROM attempt_snapshots t",
        ),
        (
            "attempt_responses",
            "SELECT row_to_json(t)::text FROM attempt_responses t",
        ),
        (
            "attempt_ops",
            "SELECT row_to_json(t)::text FROM attempt_ops t",
        ),
        (
            "attempt_annotations",
            "SELECT row_to_json(t)::text FROM attempt_annotations t",
        ),
    ] {
        let dump: Vec<String> = sqlx::query_scalar(sql)
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
        let dump = dump.join("\n");
        for token in [&first_token, &second_token] {
            assert!(!dump.contains(token.as_str()), "{table} holds a token");
        }
    }
    let replies: Vec<String> =
        sqlx::query_scalar("SELECT body::text FROM idempotency_keys WHERE body IS NOT NULL")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    let replies = replies.join("\n");
    assert!(
        !replies.contains(&first_token),
        "the dead token of the create reply is gone"
    );
    assert!(replies.contains(&second_token));

    // Not in any reply but create and claim.
    let status = api.status_of(caller, &id).await.text();
    let content = api.content_of(caller, &id).await.text();
    let notes = api.get_annotations(caller, &id).await.text();
    for text in [status, content, notes, lost.text(), saved.text()] {
        assert!(!text.contains(&first_token) && !text.contains(&second_token));
    }

    // A whole exam: events, heartbeat, leave, a submit while content is down, then the grade.
    let runner = Caller::new();
    let exam = api.started_exam(runner).await;
    assert_eq!(api.heartbeat(&exam, Some(1_000)).await.status, 200);
    let answers = [
        op(&exam.questions[0], 1, json!(SECRET_ANSWER), api.now()),
        op(&exam.questions[38], 1, json!(["south", "north"]), api.now()),
    ];
    assert_eq!(
        api.save(runner, &exam.id, &exam.token, &answers)
            .await
            .status,
        200
    );
    assert_eq!(api.leave(&exam).await.status, 204);
    api.content
        .answer_answers(Err(practice::content::ContentError::Unavailable));
    let submitted = api.submit(&exam, "user", &[]).await;
    assert_eq!(submitted.json()["state"], "submitted");
    api.content
        .answer_answers(Ok(support::answers_body(&exam.snapshot)));
    api.clock.advance(31);
    practice::clock::sweeper::run_once(&api.state).await;
    assert_eq!(
        api.status_of(runner, &exam.id).await.json()["state"],
        "graded"
    );
    for (table, sql) in [
        (
            "attempt_events",
            "SELECT row_to_json(t)::text FROM attempt_events t",
        ),
        (
            "outbox_events",
            "SELECT row_to_json(t)::text FROM outbox_events t",
        ),
    ] {
        let dump = sqlx::query_scalar::<_, String>(sql)
            .fetch_all(&api.db.pool)
            .await
            .unwrap()
            .join("\n");
        assert!(!dump.contains(&exam.token), "{table} holds a token");
        assert!(!dump.contains(SECRET_ANSWER), "{table} holds an answer");
    }

    let logs = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(!logs.is_empty(), "the capture works: something was logged");
    for (what, value) in [
        ("first token", first_token.as_str()),
        ("second token", second_token.as_str()),
        ("token prefix", "ls_"),
        ("answer value", SECRET_ANSWER),
        ("question prompt", "Question 1"),
        ("exam token", exam.token.as_str()),
        ("a key", "north"),
        ("a key", "south"),
        ("hash", &hex(&stored)),
    ] {
        assert!(!logs.contains(value), "{what} is in the logs");
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
