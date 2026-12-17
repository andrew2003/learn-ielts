//! `POST /internal/v1/tts/links`: short-lived links of stored speech, only for its owner
//! (F07-R06).

#![cfg(test)]

mod support;

use serde_json::{Value, json};
use support::files::capture_logs;
use support::{Api, Caller, Reply, post};
use uuid::Uuid;

const LINKS: &str = "/internal/v1/tts/links";

/// A stored audio row of `owner`, `None` for the shared text of the system.
async fn audio(api: &Api, owner: Option<Uuid>, voice: &str) -> Uuid {
    let id = Uuid::now_v7();
    let key = owner.unwrap_or_else(Uuid::nil);
    sqlx::query(
        "INSERT INTO tts_audio (id, owner_key, owner_user_id, voice_id, text_sha256, unit, \
         char_count, object_key, content_type, byte_size, duration_ms, provider, model, \
         profile_version, created_at) \
         VALUES ($1, $2, $3, $4, repeat('a', 64), 'word', 4, $5, 'audio/wav', 100, 500, 'fake', \
         'fake', 1, $6)",
    )
    .bind(id)
    .bind(key)
    .bind(owner)
    .bind(voice)
    .bind(format!("tts/{key}/{voice}/{id}.wav"))
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    id
}

async fn links(api: &Api, service: &str, body: &Value) -> Reply {
    api.send(api.as_service(post(LINKS).fresh_key().json(body), service))
        .await
}

#[tokio::test]
async fn f07_r06_audio_links_only_for_the_owner() {
    let (logs, _guard) = capture_logs();
    let api = Api::new().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let own = audio(&api, Some(user), "voice-a").await;
    let shared = audio(&api, None, "voice-b").await;
    let foreign = audio(&api, Some(other), "voice-c").await;
    let body = json!({"user_id": user, "audio_ids": [shared, foreign, Uuid::now_v7(), own, own]});

    let reply = links(&api, "learning", &body).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let items = reply.json()["items"].as_array().unwrap().clone();
    let ids: Vec<&str> = items
        .iter()
        .map(|item| item["audio_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [shared.to_string(), own.to_string()]);
    for item in &items {
        let url = item["url"].as_str().unwrap();
        assert!(url.contains(item["audio_id"].as_str().unwrap()), "{url}");
        let expires = time::OffsetDateTime::parse(
            item["expires_at"].as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!((expires - api.now()).whole_hours(), 4);
        assert!(!logs.text().contains(url), "a link was logged");
    }

    // Only `learning`, and only signed as a service.
    assert_eq!(links(&api, "practice", &body).await.status, 403);
    let caller = Caller {
        user_id: user,
        session_id: Uuid::now_v7(),
        device_id: Uuid::now_v7(),
    };
    let as_user = api.as_user(post(LINKS).fresh_key().json(&body), caller);
    assert_eq!(api.send(as_user).await.status, 401);
    let no_key = api.as_service(post(LINKS).json(&body), "learning");
    assert_eq!(api.send(no_key).await.status, 400);

    for wrong in [
        json!({"user_id": user, "audio_ids": []}),
        json!({"user_id": user, "audio_ids": vec![own; 101]}),
        json!({"user_id": user, "audio_ids": ["x"]}),
        json!({"audio_ids": [own]}),
        json!({"user_id": user, "audio_ids": [own], "extra": 1}),
    ] {
        let reply = links(&api, "learning", &wrong).await;
        assert_eq!(reply.status, 422, "{wrong}: {}", reply.text());
    }
}
