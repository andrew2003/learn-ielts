#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::practice::{ActiveExam, PracticeError};
use support::Api;
use support::dictionary::load_fixtures;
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
async fn f07_r02_lookup_logs_no_query() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    load_fixtures(&api.db.pool, api.now()).await;
    let user = Uuid::now_v7();
    buffer.0.lock().unwrap().clear();
    let path = "/api/v1/dictionary/lookup?q=SecretWord";
    // The lock warns when `practice` is silent: the log is known to be working.
    api.practice.answer(Err(PracticeError::Unavailable));
    assert_eq!(api.get_as(Uuid::now_v7(), path).await.status, 200);
    api.practice.answer(Ok(ActiveExam::default()));
    assert_eq!(api.get_as(user, path).await.status, 200);
    assert_eq!(api.get_as(user, &format!("{path}%01")).await.status, 422);
    let examinee = Uuid::now_v7();
    api.practice.open_exam(&[Uuid::now_v7()]);
    assert_eq!(api.get_as(examinee, path).await.status, 409);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(log.contains("practice did not answer"));
    for secret in ["secretword", &user.to_string(), &examinee.to_string()] {
        assert!(!log.contains(secret), "the log holds {secret}");
    }
}
