//! The HTTP client of ai-media against a small local server.
#![cfg(test)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use common::auth::InternalKey;
use common::events::{Clock, SystemClock};
use content::ai_media::http::HttpAiMedia;
use content::ai_media::{AiMedia, ClientError, NewJob};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default)]
struct Seen {
    token: Option<String>,
    idempotency: Option<String>,
    body: Option<Value>,
}

type Shared = Arc<Mutex<Seen>>;

async fn create(
    State(seen): State<Shared>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<Value>,
) -> impl IntoResponse {
    let mut seen = seen.lock().unwrap();
    seen.token = headers
        .get("X-Internal-Auth")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    seen.idempotency = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let status = match body["input"]["status"].as_u64() {
        Some(code) => StatusCode::from_u16(u16::try_from(code).unwrap()).unwrap(),
        None => StatusCode::ACCEPTED,
    };
    seen.body = Some(body);
    (
        status,
        axum::Json(json!({"job_id": Uuid::nil(), "state": "queued"})),
    )
}

async fn result(Path(id): Path<String>) -> impl IntoResponse {
    match id.as_str() {
        "00000000-0000-0000-0000-000000000001" => (StatusCode::CONFLICT, axum::Json(json!({}))),
        "00000000-0000-0000-0000-000000000002" => (StatusCode::NOT_FOUND, axum::Json(json!({}))),
        _ => (
            StatusCode::OK,
            axum::Json(json!({"job_id": id, "kind": "import.ocr", "schema": "x@1",
                "output": null, "warnings": [{"path": "", "code": "NEEDS_CHECK"}]})),
        ),
    }
}

async fn serve() -> (String, Shared) {
    let seen: Shared = Arc::default();
    let app = Router::new()
        .route("/internal/v1/jobs", post(create))
        .route("/internal/v1/jobs/{id}/result", get(result))
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

fn job(status: Option<u64>) -> NewJob {
    NewJob {
        kind: "import.ocr".to_owned(),
        user_id: Uuid::now_v7(),
        resource_type: "import".to_owned(),
        resource_id: Uuid::now_v7(),
        dedupe_key: "a:b:c:d".to_owned(),
        idempotency_key: Uuid::now_v7(),
        input: json!({"status": status}),
    }
}

#[tokio::test]
async fn f01_r26_the_client_signs_a_service_token_and_sends_the_key() {
    let (url, seen) = serve().await;
    let key = InternalKey::development();
    let client = HttpAiMedia::new(&url, key.clone(), Arc::new(SystemClock)).unwrap();
    let new = job(None);
    let id = client.create_job(&new).await.unwrap();
    assert_eq!(id, Uuid::nil());
    let seen = seen.lock().unwrap();
    let claims = key
        .verify(seen.token.as_deref().unwrap(), SystemClock.now())
        .unwrap();
    assert_eq!(claims.iss, "content");
    assert!(
        claims.is_service_only(),
        "the user id goes in the body, not the token"
    );
    assert_eq!(seen.idempotency, Some(new.idempotency_key.to_string()));
    let body = seen.body.as_ref().unwrap();
    assert_eq!(body["user_id"], json!(new.user_id));
    assert_eq!(
        body["resource"],
        json!({"type": "import", "id": new.resource_id})
    );
    assert_eq!(body["priority"], "now");
}

#[tokio::test]
async fn f01_r26_server_errors_are_retried_and_other_refusals_are_not() {
    let (url, _) = serve().await;
    let client = HttpAiMedia::new(&url, InternalKey::development(), Arc::new(SystemClock)).unwrap();
    for (status, expected) in [
        (500, ClientError::Retryable),
        (503, ClientError::Retryable),
        (429, ClientError::Retryable),
        (422, ClientError::Permanent),
        (409, ClientError::Permanent),
        (403, ClientError::Permanent),
    ] {
        let error = client.create_job(&job(Some(status))).await.unwrap_err();
        assert_eq!(error, expected, "{status}");
        assert!(
            !error.to_string().contains("00000000"),
            "no body in the text"
        );
    }
}

#[tokio::test]
async fn f01_r26_a_result_that_is_not_ready_is_waited_for() {
    let (url, _) = serve().await;
    let client = HttpAiMedia::new(&url, InternalKey::development(), Arc::new(SystemClock)).unwrap();
    let not_ready = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
    let unknown = Uuid::parse_str("00000000-0000-0000-0000-000000000002").unwrap();
    assert_eq!(
        client.result(not_ready, Uuid::nil()).await.unwrap_err(),
        ClientError::Retryable
    );
    assert_eq!(
        client.result(unknown, Uuid::nil()).await.unwrap_err(),
        ClientError::Permanent
    );
    let found = client.result(Uuid::now_v7(), Uuid::nil()).await.unwrap();
    assert_eq!(found.schema, "x@1");
    assert_eq!(found.output, None);
    assert_eq!(found.warnings[0].code, "NEEDS_CHECK");
}

#[tokio::test]
async fn f01_r26_an_unreachable_server_is_retried_later() {
    let client = HttpAiMedia::new(
        "http://127.0.0.1:1",
        InternalKey::development(),
        Arc::new(SystemClock),
    )
    .unwrap();
    assert_eq!(
        client.create_job(&job(None)).await.unwrap_err(),
        ClientError::Retryable
    );
}
