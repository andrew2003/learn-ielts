#![cfg(test)]

mod support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use practice::content::ContentError;
use serde_json::{Value, json};
use support::{Api, Caller, create_request, get, snapshot_of};
use uuid::Uuid;

const FORBIDDEN: [&str; 12] = [
    "accepted",
    "accepted_set",
    "answer",
    "answers",
    "evidence",
    "transcript",
    "explanation",
    "words",
    "key",
    "ai",
    "secret_value",
    "hidden",
];

/// Every object key at any depth of `value`.
fn keys_of(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (name, inner) in map {
                found.insert(name.clone());
                // `word_limit` is the question's own limit {words, numbers}, not recognised words.
                if name != "word_limit" {
                    keys_of(inner, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys_of(item, found)),
        _ => {}
    }
}

fn contract_paths() -> BTreeSet<String> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api/openapi/practice.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let mut paths = BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        if line == "paths:" {
            inside = true;
        } else if inside && !line.starts_with(' ') && !line.is_empty() {
            break;
        } else if inside
            && let Some(path) = line.strip_prefix("  /")
            && let Some(path) = path.strip_suffix(':')
        {
            paths.insert(format!("/{path}"));
        }
    }
    paths
}

#[tokio::test(flavor = "multi_thread")]
async fn every_served_route_is_in_the_contract_and_other_paths_are_a_plain_404() {
    let api = Api::new().await;
    let contract = contract_paths();
    for path in practice::api::route_paths() {
        assert!(path == "/ready" || contract.contains(path), "{path}");
    }
    let caller = Caller::new();
    for path in [
        "/api/v1/nothing",
        "/internal/v1/snapshots",
        "/api/v1/attempts/x/y/z",
    ] {
        let reply = api.call(caller, get(path)).await;
        assert_eq!(reply.status, 404, "{path}");
        assert_eq!(
            reply.header("content-type").as_deref(),
            Some("application/problem+json")
        );
    }
    assert_eq!(api.send(get("/api/v1/attempts/x")).await.status, 401);
    assert_eq!(api.send(get("/ready")).await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn t1_51_service_token_rules() {
    let api = Api::new().await;
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    let body = json!({
        "mode": "exam",
        "target": {"type": "section", "id": section},
        "options": {"device_name": "Chrome"},
    });
    let unsigned = api
        .send(support::post("/api/v1/attempts").fresh_key().json(&body))
        .await;
    assert_eq!(unsigned.status, 401);
    let service = api
        .send(api.as_service(support::post("/api/v1/attempts").fresh_key().json(&body)))
        .await;
    assert_eq!(service.status, 401);
    let garbage = api
        .send(
            support::post("/api/v1/attempts")
                .fresh_key()
                .header("X-Internal-Auth", "not-a-token")
                .json(&body),
        )
        .await;
    assert_eq!(garbage.status, 401);
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn creating_an_exam_gives_a_sound_check_attempt_with_a_lease() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    let snapshot = api.serve_snapshot(section);
    let reply = api
        .create_exam(caller, section, "  Chrome on a desk  ")
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["state"], "sound_check");
    assert_eq!(body["mode"], "exam");
    assert_eq!(body["version_id"], snapshot["version_id"]);
    assert_eq!(body["lease"]["device_name"], "Chrome on a desk");
    assert_eq!(body["lease"]["possibly_gone"], false);
    assert_eq!(body["interruptions"], json!({"count": 0, "total_ms": 0}));
    assert_eq!(body["flags"], json!([]));
    assert!(body["lease_token"].as_str().unwrap().starts_with("ls_"));
    assert_eq!(body["rules"]["review_ms"], 120_000);
    assert_eq!(body["rules"]["replay"], false);
    assert_eq!(
        body["rules"]["interrupt_limit"],
        json!({"count": 2, "total_ms": 600_000})
    );
    assert_eq!(body["audio"].as_array().unwrap().len(), 4);
    assert_eq!(body["audio"][0]["segments"][1]["kind"], "silence");
    assert!(body.get("remaining_ms").is_none());
    assert_eq!(api.content.asked(), [(caller.user_id, section)]);
    let status = api.status_of(caller, body["id"].as_str().unwrap()).await;
    assert_eq!(status.status, 200);
    let status = status.json();
    assert_eq!(status["state"], "sound_check");
    assert!(status.get("lease_token").is_none());
    assert!(status.get("remaining_ms").is_none());
    assert_eq!(status["lease"]["device_name"], "Chrome on a desk");
}

#[tokio::test(flavor = "multi_thread")]
async fn f01_r28_attempt_keeps_its_version() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    let first = api.serve_snapshot(section);
    let created = api.create_exam(caller, section, "Chrome").await.json();
    let id = created["id"].as_str().unwrap();
    let before = api.content_of(caller, id).await.json();
    let newer = snapshot_of(section, &[1, 2, 3, 4]);
    assert_ne!(newer["version_id"], first["version_id"]);
    api.content.answer(Ok(newer));
    let after = api.content_of(caller, id).await;
    assert_eq!(after.status, 200);
    assert_eq!(after.json(), before);
    assert_eq!(after.json()["version_id"], first["version_id"]);
    assert_eq!(after.json()["questions"].as_array().unwrap().len(), 40);
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r08_part_3_without_audio_is_422_and_nothing_is_stored() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.content.answer(Ok(snapshot_of(section, &[1, 2, 4])));
    let reply = api.create_exam(caller, section, "Chrome").await;
    assert_eq!(reply.status, 422, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["code"], "EXAM_NOT_ALLOWED");
    assert_eq!(
        body["errors"],
        json!([{"field": "target.id", "code": "MISSING_AUDIO"}])
    );
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 0);
    assert_eq!(
        api.db.count("SELECT count(*) FROM attempt_snapshots").await,
        0
    );
    // The key of a refused call is free again.
    api.content.answer(Ok(snapshot_of(section, &[1, 2, 3, 4])));
    assert_eq!(api.create_exam(caller, section, "Chrome").await.status, 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r08_content_refusal_is_mapped() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    for (answer, status, code) in [
        (
            ContentError::NotAllowed(vec!["MISSING_ANSWERS".to_owned()]),
            422,
            "EXAM_NOT_ALLOWED",
        ),
        (ContentError::NotFound, 404, "NOT_FOUND"),
        (ContentError::Withdrawn, 410, "TEST_WITHDRAWN"),
        (ContentError::Unavailable, 503, "UNAVAILABLE"),
    ] {
        api.content.answer(Err(answer));
        let reply = api.create_exam(caller, section, "Chrome").await;
        assert_eq!(reply.status, status, "{}", reply.text());
        assert_eq!(reply.code(), code);
        if status == 422 {
            assert_eq!(
                reply.json()["errors"],
                json!([{"field": "target.id", "code": "MISSING_ANSWERS"}])
            );
        }
    }
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 0);
    // A snapshot of another section than the one asked for is not believed.
    api.content
        .answer(Ok(snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4])));
    assert_eq!(api.create_exam(caller, section, "Chrome").await.status, 503);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_content_of_an_attempt_has_no_answers_at_any_depth() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    let mut dirty = snapshot_of(section, &[1, 2, 3, 4]);
    let extras = [
        ("accepted", json!(["library"])),
        ("answer", json!("SECRETVALUE-answer")),
        ("evidence", json!({"start_ms": 1})),
        ("transcript", json!("SECRETVALUE-transcript")),
        ("explanation", json!("SECRETVALUE-explanation")),
        ("words", json!(["SECRETVALUE-word"])),
        ("key", json!("SECRETVALUE-key")),
        ("ai", json!({"draft": "SECRETVALUE-ai"})),
        ("hidden", json!("SECRETVALUE-hidden")),
    ];
    for (name, value) in &extras {
        dirty[*name] = value.clone();
        dirty["questions"][0][*name] = value.clone();
        dirty["questions"][39][*name] = value.clone();
        dirty["audio"][0][*name] = value.clone();
        dirty["audio"][0]["segments"][0][*name] = value.clone();
        dirty["parts"][0][*name] = value.clone();
    }
    dirty["questions"][38]["group"]["accepted_set"] = json!(["A", "SECRETVALUE-set"]);
    dirty["questions"][38]["word_limit"]["answer"] = json!("SECRETVALUE-limit");
    api.content.answer(Ok(dirty));
    let created = api.create_exam(caller, section, "Chrome").await;
    assert_eq!(created.status, 201, "{}", created.text());
    let id = created.json()["id"].as_str().unwrap().to_owned();
    let content = api.content_of(caller, &id).await;
    assert_eq!(content.status, 200);
    let stored: String = sqlx::query_scalar("SELECT content::text FROM attempt_snapshots")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    for (what, text) in [
        ("create", created.text()),
        ("content", content.text()),
        ("column", stored.clone()),
    ] {
        assert!(!text.contains("SECRETVALUE"), "{what}: {text}");
        assert!(!text.contains("accepted"), "{what}");
        let value: Value = serde_json::from_str(&text).unwrap();
        let mut keys = BTreeSet::new();
        keys_of(&value, &mut keys);
        for name in FORBIDDEN {
            assert!(!keys.contains(name), "{what} has {name}");
        }
    }
    let group = &content.json()["questions"][38]["group"];
    assert_eq!(group["questions"], json!([39, 40]));
    assert!(group.get("accepted_set").is_none());
    assert_eq!(content.json()["questions"].as_array().unwrap().len(), 40);
    assert!(content.json()["attempt_id"].is_string());
    assert_eq!(content.json()["rules"]["review_ms"], 120_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_practice_mode_and_other_skills_are_refused() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    let practice = api
        .call(
            caller,
            support::post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": "practice",
                "target": {"type": "section", "id": section},
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(practice.status, 422);
    assert_eq!(practice.code(), "PRACTICE_MODE_NOT_AVAILABLE");
    assert!(api.content.asked().is_empty());
    let mut reading = snapshot_of(section, &[1, 2, 3, 4]);
    reading["skill"] = json!("reading");
    api.content.answer(Ok(reading));
    let refused = api.create_exam(caller, section, "Chrome").await;
    assert_eq!(refused.status, 422);
    assert_eq!(refused.code(), "EXAM_NOT_ALLOWED");
    assert_eq!(
        refused.json()["errors"],
        json!([{"field": "target.id", "code": "SKILL_NOT_AVAILABLE"}])
    );
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_create_bodies_are_422_and_name_the_field() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    let long = "x".repeat(101);
    for (body, field) in [
        (
            json!({"mode": "exam", "target": {"type": "test", "id": section}, "options": {"device_name": "a"}}),
            "target.type",
        ),
        (
            json!({"mode": "exam", "target": {"type": "section", "id": "no"}, "options": {"device_name": "a"}}),
            "target.id",
        ),
        (
            json!({"mode": "exam", "target": {"type": "section", "id": section}, "options": {"device_name": "   "}}),
            "options.device_name",
        ),
        (
            json!({"mode": "exam", "target": {"type": "section", "id": section}, "options": {"device_name": long}}),
            "options.device_name",
        ),
        (
            json!({"mode": "exam", "target": {"type": "section", "id": section}}),
            "options",
        ),
        (
            json!({"mode": "exam", "target": {"type": "section", "id": section}, "options": {"device_name": "a"}, "user_id": Uuid::now_v7()}),
            "user_id",
        ),
        (
            json!({"mode": "exam", "target": {"type": "section", "id": section}, "options": {"device_name": "a"}, "state": "graded"}),
            "state",
        ),
    ] {
        let reply = api
            .call(
                caller,
                support::post("/api/v1/attempts").fresh_key().json(&body),
            )
            .await;
        assert_eq!(reply.status, 422, "{field}: {}", reply.text());
        let fields: Vec<String> = reply.json()["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["field"].as_str().unwrap().to_owned())
            .collect();
        assert!(fields.contains(&field.to_owned()), "{field} in {fields:?}");
    }
    let no_key = api.call(caller, create_request(section, "Chrome")).await;
    assert_eq!(no_key.status, 400);
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_second_exam_gets_409_with_the_open_attempt_id() {
    let api = Api::new().await;
    let caller = Caller::new();
    let first = api.open_exam(caller).await;
    let again = api.open_exam_reply(caller).await;
    assert_eq!(again.status, 409, "{}", again.text());
    assert_eq!(again.code(), "ACTIVE_ATTEMPT_EXISTS");
    assert_eq!(again.json()["attempt_id"], first["id"]);
    // The content call is not made when an exam is open.
    let asked = api.content.asked().len();
    api.open_exam_reply(caller).await;
    assert_eq!(api.content.asked().len(), asked);
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_ten_creates_at_once_leave_one_attempt() {
    let api = std::sync::Arc::new(Api::new().await);
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    let handles: Vec<_> = (0..10)
        .map(|_| {
            let api = api.clone();
            tokio::spawn(async move { api.create_exam(caller, section, "Chrome").await })
        })
        .collect();
    let mut created = Vec::new();
    let mut refused = Vec::new();
    for handle in handles {
        let reply = handle.await.unwrap();
        match reply.status {
            201 => created.push(reply.json()),
            409 => refused.push(reply.json()),
            other => panic!("{other}: {}", reply.text()),
        }
    }
    assert_eq!(created.len(), 1);
    assert_eq!(refused.len(), 9);
    for body in refused {
        assert_eq!(body["code"], "ACTIVE_ATTEMPT_EXISTS");
        assert_eq!(body["attempt_id"], created[0]["id"]);
    }
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM attempt_snapshots").await,
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r03_same_key_again_returns_the_same_attempt() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    let key = Uuid::now_v7();
    let first = api
        .call(caller, create_request(section, "Chrome").key(key))
        .await;
    assert_eq!(first.status, 201);
    let second = api
        .call(caller, create_request(section, "Chrome").key(key))
        .await;
    assert_eq!(second.status, 200, "{}", second.text());
    assert_eq!(second.json()["id"], first.json()["id"]);
    assert_eq!(second.json()["lease_token"], first.json()["lease_token"]);
    assert_eq!(api.content.asked().len(), 1);
    let other = api
        .call(caller, create_request(section, "Safari").key(key))
        .await;
    assert_eq!(other.status, 409);
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
    assert_eq!(api.db.count("SELECT count(*) FROM attempts").await, 1);
}
