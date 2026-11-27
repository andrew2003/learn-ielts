#![cfg(test)]

//! The real HTTP client against a small stand-in for `content`.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use common::auth::{INTERNAL_AUTH_HEADER, InternalKey};
use common::events::SystemClock;
use practice::content::http::HttpContent;
use practice::content::{Content, ContentError};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use uuid::Uuid;

#[derive(Default)]
struct Seen {
    bodies: Vec<Value>,
    tokens: Vec<String>,
    status: u16,
    reply: Value,
}

type Shared = Arc<Mutex<Seen>>;

async fn handle(State(seen): State<Shared>, headers: HeaderMap, body: String) -> impl IntoResponse {
    let mut seen = seen.lock().unwrap();
    seen.bodies.push(serde_json::from_str(&body).unwrap());
    seen.tokens.push(
        headers
            .get(INTERNAL_AUTH_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned(),
    );
    (
        StatusCode::from_u16(seen.status).unwrap(),
        axum::Json(seen.reply.clone()),
    )
}

async fn stand_in() -> (String, Shared) {
    let seen: Shared = Arc::default();
    let router = Router::new()
        .route("/internal/v1/snapshots", post(handle))
        .with_state(seen.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, seen)
}

#[tokio::test]
async fn f03_r08_the_client_signs_the_call_and_maps_every_answer() {
    let (url, seen) = stand_in().await;
    let key = InternalKey::development();
    let client = HttpContent::new(&url, key.clone(), Arc::new(SystemClock)).unwrap();
    let (user, section) = (Uuid::now_v7(), Uuid::now_v7());

    seen.lock().unwrap().status = 200;
    seen.lock().unwrap().reply = json!({"version_id": "x", "extra": "kept as raw"});
    let ok = client.snapshot(user, section).await.unwrap();
    assert_eq!(ok["version_id"], "x");

    {
        let seen = seen.lock().unwrap();
        assert_eq!(
            seen.bodies[0],
            json!({"section_id": section, "user_id": user})
        );
        let claims = key
            .verify(&seen.tokens[0], time::OffsetDateTime::now_utc())
            .unwrap();
        assert_eq!(claims.iss, "practice");
        assert!(claims.is_service_only());
    }

    for (status, reply, expected) in [
        (404, json!({}), ContentError::NotFound),
        (410, json!({}), ContentError::Withdrawn),
        (
            422,
            json!({"errors": [
                {"field": "section_id", "code": "MISSING_AUDIO"},
                {"field": "section_id", "code": "MISSING_ANSWERS"},
            ]}),
            ContentError::NotAllowed(vec![
                "MISSING_AUDIO".to_owned(),
                "MISSING_ANSWERS".to_owned(),
            ]),
        ),
        (422, json!({"errors": []}), ContentError::Unavailable),
        (500, json!({}), ContentError::Unavailable),
        (401, json!({}), ContentError::Unavailable),
    ] {
        {
            let mut seen = seen.lock().unwrap();
            seen.status = status;
            seen.reply = reply;
        }
        assert_eq!(
            client.snapshot(user, section).await.unwrap_err(),
            expected,
            "{status}"
        );
    }
}

#[tokio::test]
async fn an_unreachable_content_is_unavailable_and_a_huge_answer_is_refused() {
    let client = HttpContent::new(
        "http://127.0.0.1:1",
        InternalKey::development(),
        Arc::new(SystemClock),
    )
    .unwrap();
    assert_eq!(
        client
            .snapshot(Uuid::now_v7(), Uuid::now_v7())
            .await
            .unwrap_err(),
        ContentError::Unavailable
    );
    let (url, seen) = stand_in().await;
    {
        let mut seen = seen.lock().unwrap();
        seen.status = 200;
        seen.reply = json!({"filler": "x".repeat(3 * 1_048_576)});
    }
    let client = HttpContent::new(&url, InternalKey::development(), Arc::new(SystemClock)).unwrap();
    assert_eq!(
        client
            .snapshot(Uuid::now_v7(), Uuid::now_v7())
            .await
            .unwrap_err(),
        ContentError::Unavailable
    );
}
