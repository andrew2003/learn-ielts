#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use serde_json::json;
use support::{Harness, post, secret_of, totp};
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
async fn f14_r07_setup_verify_recovery_leave_no_secret() {
    let harness = Harness::new().await;
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let staff = harness.staff("hidden.admin@example.test", "admin").await;

    let setup = harness
        .send(harness.as_staff(post("/api/v1/auth/2fa/setup").fresh_key(), &staff))
        .await;
    let url = setup.json()["otpauth_url"].as_str().unwrap().to_owned();
    let encoded = url
        .split_once("secret=")
        .and_then(|(_, rest)| rest.split('&').next())
        .unwrap()
        .to_owned();
    let secret = secret_of(&url);
    let first_code = totp(&secret, harness.now());
    let verified = harness
        .send(
            harness.as_staff(
                post("/api/v1/auth/2fa/verify")
                    .fresh_key()
                    .json(&json!({"code": first_code})),
                &staff,
            ),
        )
        .await;
    assert_eq!(verified.status, 200, "{}", verified.text());
    let recovery: Vec<String> = verified.json()["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap().to_owned())
        .collect();
    harness.clock.advance(60);
    let used = harness
        .send(
            harness.as_staff(
                post("/api/v1/auth/2fa/recovery")
                    .fresh_key()
                    .json(&json!({"recovery_code": recovery[0]})),
                &staff,
            ),
        )
        .await;
    assert_eq!(used.status, 204, "{}", used.text());
    let second_code = totp(&secret, harness.now());
    let proof = harness
        .send(
            harness.as_staff(
                post("/api/v1/auth/step-up")
                    .fresh_key()
                    .json(&json!({"code": second_code})),
                &staff,
            ),
        )
        .await;
    assert_eq!(proof.status, 200, "{}", proof.text());
    let token = proof.json()["step_up_token"].as_str().unwrap().to_owned();

    let stored: i64 = harness
        .count("SELECT count(*) FROM idempotency_keys WHERE path LIKE '/api/v1/auth/2fa%' OR path = '/api/v1/auth/step-up'")
        .await;
    assert_eq!(stored, 0, "nothing of these calls is remembered");

    let logs = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(!logs.is_empty(), "the capture works: something was logged");
    let mut secrets = vec![
        ("email", "hidden.admin".to_owned()),
        ("secret", encoded),
        ("otpauth URL", "otpauth://".to_owned()),
        ("step-up token", token),
        ("access token", staff.access.clone()),
    ];
    secrets.extend(recovery.into_iter().map(|code| ("recovery code", code)));
    for (what, value) in secrets {
        assert!(!logs.contains(&value), "the logs hold the {what}");
    }
}
