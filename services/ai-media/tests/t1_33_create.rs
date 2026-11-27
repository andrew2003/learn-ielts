#![cfg(test)]

mod support;

use serde_json::{Value, json};
use support::{Api, Caller, FnHandler, job_body, output, post, registry_of};
use uuid::Uuid;

#[tokio::test]
async fn f14_r02_create_job_answers_202_with_job_id_queued_and_profile_version() {
    let api = Api::new().await;
    let reply = api.create("content", &job_body("import.ocr", None)).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    let body = reply.json();
    assert!(Uuid::parse_str(body["job_id"].as_str().unwrap()).is_ok());
    assert_eq!(body["state"], "queued");
    assert_eq!(body["profile_version"], 1);
    let split = api
        .create("content", &job_body("import.page_split", None))
        .await;
    assert_eq!(split.status, 202);
    assert_eq!(split.json()["profile_version"], Value::Null);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM jobs WHERE profile IS NULL AND kind = 'import.page_split'")
            .await,
        1
    );
}

#[tokio::test]
async fn f14_r02_create_job_same_idempotency_key_returns_the_same_job() {
    let api = Api::new().await;
    let key = Uuid::now_v7();
    let body = job_body("import.ocr", None);
    let first = api.create_with_key("content", key, &body).await;
    let second = api.create_with_key("content", key, &body).await;
    assert_eq!((first.status, second.status), (202, 202));
    assert_eq!(first.json()["job_id"], second.json()["job_id"]);
    assert_eq!(api.db.count("SELECT count(*) FROM jobs").await, 1);
    let other = api
        .create_with_key("content", key, &job_body("import.detect_tests", None))
        .await;
    assert_eq!(other.status, 409);
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
    let another_service = api.create_with_key("practice", key, &body).await;
    assert_eq!(another_service.status, 202);
    assert_ne!(first.json()["job_id"], another_service.json()["job_id"]);
    let missing = api
        .send(api.as_service(post("/internal/v1/jobs").json(&body), "content"))
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.code(), "IDEMPOTENCY_KEY_REQUIRED");
}

#[tokio::test]
async fn f14_r02_create_job_same_dedupe_key_while_live_returns_the_live_job() {
    let api = Api::new().await;
    let mut body = job_body("import.ocr", None);
    body["dedupe_key"] = json!("import:1:ocr");
    let first = api.create("content", &body).await;
    let second = api.create("content", &body).await;
    assert_eq!(first.json()["job_id"], second.json()["job_id"]);
    assert_eq!(second.status, 202);
    assert_eq!(api.db.count("SELECT count(*) FROM jobs").await, 1);
    let id: Uuid = first.json()["job_id"].as_str().unwrap().parse().unwrap();
    let handler = FnHandler::of(|_| async { Ok(output("x")) });
    let worker = api.worker(registry_of("import.ocr", handler));
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(api.state_of(id).await, "succeeded");
    let third = api.create("content", &body).await;
    assert_ne!(third.json()["job_id"], first.json()["job_id"]);
    assert_eq!(api.db.count("SELECT count(*) FROM jobs").await, 2);
}

#[tokio::test]
async fn f14_r02_same_dedupe_key_from_two_services_gives_two_jobs() {
    let api = Api::new().await;
    let mut body = job_body("import.ocr", None);
    body["dedupe_key"] = json!("shared-key");
    let from_content = api.create("content", &body).await;
    body["resource"]["id"] = json!(Uuid::now_v7());
    let from_learning = api.create("learning", &body).await;
    assert_eq!(from_content.status, 202, "{}", from_content.text());
    assert_eq!(from_learning.status, 202, "{}", from_learning.text());
    assert_ne!(
        from_content.json()["job_id"],
        from_learning.json()["job_id"]
    );
    assert_eq!(api.db.count("SELECT count(*) FROM jobs").await, 2);
    let again = api.create("learning", &body).await;
    assert_eq!(again.json()["job_id"], from_learning.json()["job_id"]);
    assert_eq!(api.db.count("SELECT count(*) FROM jobs").await, 2);
}

#[tokio::test]
async fn f14_r02_create_job_refuses_unknown_kind_big_input_user_token_and_other_services() {
    let api = Api::new().await;
    let unknown = api
        .create("content", &job_body("grade.writing", None))
        .await;
    assert_eq!(
        (unknown.status, unknown.code().as_str()),
        (422, "UNKNOWN_KIND")
    );
    let mut big = job_body("import.ocr", None);
    big["input"] = json!({"text": "x".repeat(64 * 1024 + 1)});
    let too_big = api.create("content", &big).await;
    assert_eq!(too_big.status, 413);
    let mut huge = job_body("import.ocr", None);
    huge["input"] = json!({"text": "x".repeat(200 * 1024)});
    assert_eq!(api.create("content", &huge).await.status, 413);
    let mut edge = job_body("import.ocr", None);
    edge["input"] = json!({"t": "x".repeat(64 * 1024 - 8)});
    assert_eq!(api.create("content", &edge).await.status, 202);
    let user_token = api
        .send(
            api.as_user(
                post("/internal/v1/jobs")
                    .fresh_key()
                    .json(&job_body("import.ocr", None)),
                Caller::new(),
            ),
        )
        .await;
    assert_eq!(user_token.status, 401);
    let other = api
        .create("practice-x", &job_body("import.ocr", None))
        .await;
    assert_eq!((other.status, other.code().as_str()), (403, "FORBIDDEN"));
    let none = api
        .send(
            post("/internal/v1/jobs")
                .fresh_key()
                .json(&job_body("import.ocr", None)),
        )
        .await;
    assert_eq!(none.status, 401);
    for (field, value) in [
        ("priority", json!("whenever")),
        ("resource", json!({"type": "import"})),
        ("input", json!([1])),
        ("user_id", json!("not-a-uuid")),
        ("extra", json!(1)),
    ] {
        let mut body = job_body("import.ocr", None);
        body[field] = value;
        let reply = api.create("content", &body).await;
        assert_eq!(reply.status, 422, "{field}");
    }
    assert_eq!(api.create("content", &json!({})).await.status, 422);
    assert_eq!(
        api.send(api.as_service(post("/internal/v1/jobs").fresh_key().raw("{"), "content"))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn f14_r02_create_job_without_a_profile_is_refused() {
    let api = Api::with_profiles(ai_media::domain::profile::Profiles::empty()).await;
    let reply = api.create("content", &job_body("import.ocr", None)).await;
    assert_eq!((reply.status, reply.code().as_str()), (422, "NO_PROFILE"));
    let split = api
        .create("content", &job_body("import.page_split", None))
        .await;
    assert_eq!(split.status, 202);
}

#[tokio::test]
async fn f14_r02_user_a_cannot_read_or_cancel_user_b_job() {
    let api = Api::new().await;
    let (a, b) = (Caller::new(), Caller::new());
    let theirs = api.create_ok("import.ocr", Some(b.user_id)).await;
    let nobodys = api.create_ok("import.ocr", None).await;
    let unknown = Uuid::now_v7();
    let reference = api.get_job(a, unknown).await;
    assert_eq!(reference.status, 404);
    for id in [theirs, nobodys] {
        let read = api.get_job(a, id).await;
        assert_eq!(read.status, 404);
        assert_eq!(read.without_trace(), reference.without_trace());
        let cancel = api.cancel(a, id).await;
        assert_eq!(cancel.status, 404);
        assert_eq!(cancel.without_trace(), reference.without_trace());
        assert_eq!(api.state_of(id).await, "queued");
    }
    assert_eq!(api.get_job(b, theirs).await.status, 200);
    assert_eq!(api.events("ai-media.job.failed.v1").await.len(), 0);
    let not_a_uuid = api
        .send(api.as_user(support::get("/api/v1/jobs/nope"), a))
        .await;
    assert_eq!(not_a_uuid.status, 404);
    let service_token = api
        .send(api.as_service(support::get(&format!("/api/v1/jobs/{theirs}")), "content"))
        .await;
    assert_eq!(service_token.status, 401);
}

#[tokio::test]
async fn f14_r03_result_only_for_the_creating_service_and_only_when_done() {
    let api = Api::new().await;
    let id = api.create_ok("import.ocr", None).await;
    let early = api.result("content", id).await;
    assert_eq!((early.status, early.code().as_str()), (409, "NOT_READY"));
    let handler = FnHandler::of(|context| async move {
        let mut done = output("ocr");
        done.meta.attempts = context.attempt;
        Ok(done)
    });
    let worker = api.worker(registry_of("import.ocr", handler));
    api.drain(&worker).await;
    let done = api.result("content", id).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let body = done.json();
    assert_eq!(body["schema"], "test@1");
    assert_eq!(body["result_version"], 1);
    assert_eq!(body["meta"]["provider"], "fake");
    assert_eq!(body["output"], json!({"kind": "ocr"}));
    assert_eq!(body["warnings"], json!([]));
    assert_eq!(api.result("learning", id).await.status, 404);
    assert_eq!(api.result("content", Uuid::now_v7()).await.status, 404);
    let by_user = api
        .send(api.as_user(
            support::get(&format!("/internal/v1/jobs/{id}/result")),
            Caller::new(),
        ))
        .await;
    assert_eq!(by_user.status, 401);
}

#[tokio::test]
async fn f14_r02_migrations_run_twice_without_change() {
    let api = Api::new().await;
    let applied = common::db::run_service_migrations(&api.db.pool, &ai_media::migrator())
        .await
        .unwrap();
    assert_eq!(applied, 0);
    let services = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(
        common::db::lint::check_services_folder(&services).unwrap(),
        vec![]
    );
}

#[tokio::test]
async fn the_routes_of_the_service_are_the_ones_of_the_contract() {
    let contract = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/api/openapi/ai-media.yaml"),
    )
    .unwrap();
    for path in ai_media::api::route_paths() {
        if path == "/ready" {
            continue;
        }
        let in_contract = contract
            .lines()
            .any(|line| line.trim_end() == format!("  {}:", path));
        assert!(in_contract, "{path} is not in the contract");
    }
}
