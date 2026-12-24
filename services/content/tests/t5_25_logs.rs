#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use common::auth::{InternalClaims, Role};
use serde_json::{Value, json};
use support::{Api, Caller, Req, SeedTest, TreeSpec, post};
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

fn as_moderator(api: &Api, request: Req, staff: Caller) -> Req {
    let claims = InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), api.now())
        .with_user(
            staff.user_id,
            staff.session_id,
            staff.device_id,
            vec![Role::Moderator],
            vec![],
        );
    let token = api.internal_key.sign(&claims).unwrap();
    request.header("X-Internal-Auth", &token)
}

async fn moderate(api: &Api, staff: Caller, path: &str, body: Value) -> support::Reply {
    let request = post(path).fresh_key().json(&body);
    api.send(as_moderator(api, request, staff)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f14_r01_report_text_and_reasons_are_not_logged() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::with_memory().await;
    let (owner, staff, reporter) = (Caller::new(), Caller::new(), Caller::new());
    let import = api.import_in_preview(owner).await;
    let spec = TreeSpec::default();
    let mut seed = SeedTest::new("Logs", &spec);
    seed.import_id = Some(import);
    let made = api.seed_draft(owner.user_id, &seed).await;
    let done = api
        .send(
            api.as_user(
                post(&format!("/api/v1/imports/{import}/complete"))
                    .fresh_key()
                    .json(&json!({"visibility": "contribute", "confirm_warnings": true})),
                owner,
            ),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let item: Uuid = sqlx::query_scalar("SELECT id FROM review_items WHERE test_id = $1")
        .bind(made.test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let item_path = format!("/api/v1/admin/content/queue/{item}");
    buffer.0.lock().unwrap().clear();

    let claimed = moderate(&api, staff, &format!("{item_path}/claim"), json!({})).await;
    assert_eq!(claimed.status, 200, "{}", claimed.text());
    let approved = moderate(
        &api,
        staff,
        &format!("{item_path}/decision"),
        json!({
            "decision": "approve",
            "reason": "SECRETDECISION",
            "seen_version_ids": [made.version_id],
        }),
    )
    .await;
    assert_eq!(approved.status, 200, "{}", approved.text());
    for (body, status) in [
        (
            json!({
                "target": {"type": "test", "id": made.test_id},
                "reason": "wrong_answer",
                "detail": "SECRETDETAIL",
                "suggested_accepted": ["SECRETSUGGESTION"],
            }),
            201,
        ),
        (
            json!({
                "target": {"type": "test", "id": made.test_id},
                "reason": "SECRETCODE",
                "detail": "SECRETREFUSED",
            }),
            422,
        ),
    ] {
        let sent = api
            .send(api.as_user(
                post("/api/v1/content-reports").fresh_key().json(&body),
                reporter,
            ))
            .await;
        assert_eq!(sent.status, status, "{}", sent.text());
    }
    let taken_down = moderate(
        &api,
        staff,
        &format!("/api/v1/admin/content/tests/{}/takedown", made.test_id),
        json!({"reason": "SECRETTAKEDOWN"}),
    )
    .await;
    assert_eq!(taken_down.status, 204, "{}", taken_down.text());

    let logged = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_string();
    assert!(!logged.contains("SECRET"), "{logged}");
}
