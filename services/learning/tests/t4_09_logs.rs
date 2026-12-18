#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process. The profile
//! of a learner, an error code, a topic and the position in an item stay out of the log.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::identity::fake::FakeIdentity;
use serde_json::json;
use support::Api;
use support::daily::{new_key, seed_wrongs, standard};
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
async fn f10_r02_logs_hold_no_profile_value_error_code_or_position() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .without_time()
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    standard(&api).await;
    let when = [
        "2027-03-06T03:00:00Z",
        "2027-03-08T03:00:00Z",
        "2027-03-10T01:00:00Z",
    ];

    // A zone that does not exist: the day is built in the default zone and the log says only that.
    let unknown = Uuid::now_v7();
    seed_wrongs(&api, unknown, "GR-2-04", "ART-01", &when).await;
    api.identity
        .answer(FakeIdentity::profile_of(1, "Secretville/Marker", 45));
    let reply = api.get_as(unknown, "/api/v1/daily-session").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    let item = body["items"][0]["item_id"].as_str().unwrap().to_owned();
    let started = api
        .post_as(
            unknown,
            &format!("/api/v1/daily-session/items/{item}/progress"),
            &json!({"state": "paused", "position": {"step": "secretposition", "index": 4242}}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.text());
    assert_eq!(
        api.get_as(unknown, "/api/v1/grammar/today").await.status,
        200
    );

    // A real zone and an exam date, and a profile that cannot be had.
    let york = Uuid::now_v7();
    seed_wrongs(&api, york, "GR-2-04", "ART-01", &when).await;
    api.identity
        .answer(FakeIdentity::profile_of(2, "America/New_York", 45));
    assert_eq!(api.get_as(york, "/api/v1/daily-session").await.status, 200);
    api.identity.down(true);
    let other = Uuid::now_v7();
    assert_eq!(api.get_as(other, "/api/v1/daily-session").await.status, 200);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(
        log.contains("a time zone is not known"),
        "the check saw no log:\n{log}"
    );
    for marker in [
        "secretville",
        "secretposition",
        "4242",
        "new_york",
        "art-01",
        "gr-2-04",
        "ho_chi_minh",
    ] {
        assert!(!holds(&log, marker), "the log holds {marker}:\n{log}");
    }
    for id in [unknown, york, other] {
        assert!(!log.contains(&id.to_string()), "the log holds a user id");
    }
}

/// A marker counts only as a whole token: the digits of a query timing such as
/// `elapsed=1.42421ms` are not the position 4242.
fn holds(log: &str, marker: &str) -> bool {
    log.match_indices(marker).any(|(at, _)| {
        let before = log[..at].chars().next_back();
        let after = log[at + marker.len()..].chars().next();
        ![before, after]
            .into_iter()
            .flatten()
            .any(|c| c.is_ascii_digit() || c == '.')
    })
}
