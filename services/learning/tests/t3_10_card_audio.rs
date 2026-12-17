//! Word cards get recorded sound in the background, and reads carry short-lived links to it
//! (F07-R04, F07-R06).

#![cfg(test)]

use learning::ai_media::fake::SpeechBehaviour;
use learning::ai_media::{Accent, AiMediaError};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{api, make, path, post, read, word};
use crate::support::vocab::card;

const QUEUE: &str = "/api/v1/reviews/queue";

async fn sweep(api: &Api) {
    learning::card_audio::run_once(&api.state).await;
}

/// `(accent, state)` of the sound rows of a card.
async fn rows(api: &Api, card: &Value) -> Vec<(String, String)> {
    sqlx::query_as("SELECT accent, state FROM card_audio WHERE card_id = $1::uuid ORDER BY accent")
        .bind(card["id"].as_str().unwrap())
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
}

fn states(accent_states: &[(String, String)]) -> Vec<&str> {
    accent_states
        .iter()
        .map(|(_, state)| state.as_str())
        .collect()
}

async fn made_ready(api: &Api) {
    api.ai_media.behave_speech(SpeechBehaviour::Ready);
    api.clock.advance(5);
    sweep(api).await;
}

#[tokio::test]
async fn f07_r06_cards_get_audio_links() {
    let api = api().await;
    let user = Uuid::now_v7();
    let first = word(&api, user, "environment").await;
    assert_eq!(states(&rows(&api, &first).await), ["pending", "pending"]);

    sweep(&api).await;
    let jobs = api.ai_media.speech_jobs();
    let mut accents: Vec<Accent> = jobs.iter().map(|job| job.accent).collect();
    accents.sort_by_key(|accent| accent.as_str());
    assert_eq!(accents, [Accent::American, Accent::British]);
    assert!(
        jobs.iter()
            .all(|job| { job.user_id == user && job.text == "environment" && job.unit == "word" })
    );
    assert_ne!(jobs[0].idempotency_key, jobs[1].idempotency_key);
    let body = read(&api, user, &first).await;
    assert_eq!(body["audio_uk_url"], Value::Null);
    assert_eq!(api.ai_media.link_calls(), Vec::new());

    made_ready(&api).await;
    assert_eq!(states(&rows(&api, &first).await), ["ready", "ready"]);
    let body = read(&api, user, &first).await;
    let uk = body["audio_uk_url"].as_str().unwrap();
    let us = body["audio_us_url"].as_str().unwrap();
    assert!(uk.starts_with("https://media.test/") && uk != us);
    let calls = api.ai_media.link_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!((calls[0].0, calls[0].1.len()), (user, 2));

    let phrase = word(&api, user, "sea lion").await;
    for headword in ["harbour", "museum", "library"] {
        word(&api, user, headword).await;
    }
    // Eight sounds, five at a time.
    for _ in 0..2 {
        api.clock.advance(5);
        sweep(&api).await;
    }
    assert!(
        api.ai_media
            .speech_jobs()
            .iter()
            .any(|job| { job.text == "sea lion" && job.unit == "sentence" })
    );
    assert_eq!(states(&rows(&api, &phrase).await), ["ready", "ready"]);

    // One call for the whole page.
    let before = api.ai_media.link_calls().len();
    let reply = api.get_as(user, QUEUE).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let items = reply.json()["items"].as_array().unwrap().clone();
    assert!(items.len() >= 5);
    for item in &items {
        assert!(item["face"]["audio_uk_url"].is_string(), "{item}");
        assert!(item["face"]["audio_us_url"].is_string(), "{item}");
    }
    assert_eq!(api.ai_media.link_calls().len(), before + 1);

    api.ai_media.fail_links(Some(AiMediaError::Unavailable));
    let body = read(&api, user, &first).await;
    assert_eq!(body["audio_uk_url"], Value::Null);
    assert_eq!(body["audio_us_url"], Value::Null);
    let reply = api.get_as(user, QUEUE).await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json()["items"][0]["face"]["audio_uk_url"],
        Value::Null
    );
}

#[tokio::test]
async fn f07_r06_another_voice_is_not_kept_and_is_asked_again_a_day_later() {
    let api = api().await;
    let user = Uuid::now_v7();
    api.ai_media.behave_speech(SpeechBehaviour::Fallback);
    let first = word(&api, user, "harbour").await;
    sweep(&api).await;
    assert_eq!(states(&rows(&api, &first).await), ["none", "none"]);
    assert_eq!(read(&api, user, &first).await["audio_uk_url"], Value::Null);

    api.ai_media.behave_speech(SpeechBehaviour::Unusable);
    api.clock.advance(3_600);
    sweep(&api).await;
    assert_eq!(api.ai_media.speech_jobs().len(), 2);
    api.clock.advance(86_400);
    sweep(&api).await;
    assert_eq!(api.ai_media.speech_jobs().len(), 4);
    assert_eq!(states(&rows(&api, &first).await), ["none", "none"]);
}

#[tokio::test]
async fn f07_r06_few_sounds_are_made_at_once_and_failures_wait() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    for headword in ["harbour", "museum", "library", "station"] {
        word(&api, user, headword).await;
    }
    word(&api, other, "garden").await;
    sweep(&api).await;
    let of = |who: Uuid| {
        api.ai_media
            .speech_jobs()
            .iter()
            .filter(|job| job.user_id == who)
            .count()
    };
    assert_eq!((of(user), of(other)), (5, 2));
    // The five are still being made: they are asked about, and no sixth is started.
    api.clock.advance(5);
    sweep(&api).await;
    let asked: std::collections::BTreeSet<(String, &str)> = api
        .ai_media
        .speech_jobs()
        .iter()
        .filter(|job| job.user_id == user)
        .map(|job| (job.text.clone(), job.accent.as_str()))
        .collect();
    assert_eq!(asked.len(), 5);

    api.ai_media
        .behave_speech(SpeechBehaviour::Error(AiMediaError::Unavailable));
    api.clock.advance(5);
    sweep(&api).await;
    let calls = api.ai_media.speech_jobs().len();
    api.clock.advance(5);
    sweep(&api).await;
    // What failed waits, and keeps its place.
    assert_eq!(api.ai_media.speech_jobs().len(), calls);
}

#[tokio::test]
async fn f07_r06_sound_is_asked_for_cards_that_are_about_to_be_seen() {
    let api = api().await;
    let user = Uuid::now_v7();
    let preview = post(
        &api,
        user,
        "/api/v1/cards/imports",
        &json!({"kind": "paste", "text": "harbour\nmuseum"}),
    )
    .await;
    assert_eq!(preview.status, 201, "{}", preview.text());
    let import = preview.json()["import_id"].as_str().unwrap().to_owned();
    let commit = format!("/api/v1/cards/imports/{import}/commit");
    let committed = post(&api, user, &commit, &json!({})).await;
    assert!(committed.status < 300, "{}", committed.text());
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 2);
    assert_eq!(api.db.count("SELECT count(*) FROM card_audio").await, 0);

    // Today's review shows both, so both are asked for.
    assert_eq!(api.get_as(user, QUEUE).await.status, 200);
    assert_eq!(api.db.count("SELECT count(*) FROM card_audio").await, 4);

    let stored = card(&api.db.pool, user, "station").await;
    let opened = json!({"id": stored});
    assert_eq!(rows(&api, &opened).await, Vec::new());
    read(&api, user, &opened).await;
    assert_eq!(rows(&api, &opened).await.len(), 2);
    let reply = api.get_as(Uuid::now_v7(), &path(&opened)).await;
    assert_eq!(reply.status, 404);
}

#[tokio::test]
async fn f07_r06_a_sound_game_is_offered_once_the_words_have_sound() {
    let api = api().await;
    let user = Uuid::now_v7();
    let words = [
        "harbour", "museum", "library", "station", "garden", "monument", "rainfall", "weekday",
    ];
    let mut reviews = Vec::new();
    for headword in words {
        let made = make(&api, user, json!({"headword": headword})).await;
        reviews.push(json!({
            "op_id": Uuid::now_v7(),
            "card_id": made["id"],
            "memory": "listen",
            "game": "flashcard",
            "rating": "good",
            "elapsed_ms": 1_000,
            "reviewed_at": api.now().format(&Rfc3339).unwrap(),
        }));
    }
    let sent = post(
        &api,
        user,
        "/api/v1/sync/reviews",
        &json!({"items": reviews}),
    )
    .await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let round = "/api/v1/games/catch_sound/rounds";
    assert_eq!(post(&api, user, round, &json!({})).await.status, 404);

    api.ai_media.behave_speech(SpeechBehaviour::Ready);
    for _ in 0..4 {
        sweep(&api).await;
        api.clock.advance(5);
    }
    let before = api.ai_media.link_calls().len();
    let reply = post(&api, user, round, &json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let items = reply.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 8);
    for item in &items {
        assert!(item["audio_uk_url"].is_string(), "{item}");
        assert_eq!(item["choices"].as_array().unwrap().len(), 4);
    }
    assert_eq!(api.ai_media.link_calls().len(), before + 1);
}
