#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use identity::domain::random::{RandomSource, SystemRandom};
use support::Harness;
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

/// A code that is easy to search for; every other random value stays random.
struct KnownCode;

impl RandomSource for KnownCode {
    fn fill(&self, buffer: &mut [u8]) -> bool {
        if buffer.len() == 4 {
            buffer.copy_from_slice(&739_215u32.to_be_bytes());
            true
        } else {
            SystemRandom.fill(buffer)
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f10_r09_logs_hold_no_email_code_or_token() {
    let harness = Harness::with_random(Arc::new(KnownCode)).await;
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let email = "private.person@example.test";
    let signed = harness.sign_in(email).await;
    let refreshed = harness.refresh_with(&signed.refresh).await;
    assert_eq!(refreshed.status, 200);
    let stolen = harness.refresh_with(&signed.refresh).await;
    assert_eq!(stolen.status, 200, "within the grace time");
    harness.clock.advance(30);
    let theft = harness.refresh_with(&signed.refresh).await;
    assert_eq!(theft.status, 401);
    let wrong = harness.verify(&Uuid::now_v7().to_string(), "111111").await;
    assert_eq!(wrong.status, 422);

    let logs = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(!logs.is_empty(), "the capture works: something was logged");
    let new_refresh = refreshed.cookie("ielts_rt").unwrap();
    let secrets = [
        ("email", email),
        ("local part of the email", "private.person"),
        ("code", "739215"),
        ("access token", signed.access.as_str()),
        ("refresh token", signed.refresh.as_str()),
        ("rotated refresh token", new_refresh.as_str()),
    ];
    for (what, value) in secrets {
        assert!(!logs.contains(value), "the logs hold the {what}");
    }
    assert!(logs.contains("sign-in code sent"), "{logs}");
}
