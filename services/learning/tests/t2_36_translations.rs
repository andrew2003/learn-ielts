//! Translating sentences of a transcript for the learner (F03-R02, F03-R20, F10-R11).

#![cfg(test)]

use crate::support;

use learning::ai_media::AiMediaError;
use learning::ai_media::fake::Behaviour;
use learning::content::{ContentError, SectionTranscript, TranscriptSentence};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;
use support::Api;
use uuid::Uuid;

struct Setup {
    api: Api,
    user: Uuid,
    section: Uuid,
    sentences: Vec<Uuid>,
}

fn transcript(section: Uuid, sentences: &[(Uuid, &str)]) -> SectionTranscript {
    SectionTranscript {
        section_id: section,
        audio: vec![],
        sentences: sentences
            .iter()
            .enumerate()
            .map(|(index, (id, text))| TranscriptSentence {
                id: *id,
                part: 1,
                index: i32::try_from(index).unwrap(),
                text: (*text).to_owned(),
                speaker: None,
                start_ms: 0,
                end_ms: 1000,
                question_numbers: vec![],
                words: vec![],
            })
            .collect(),
    }
}

async fn setup_with(api: Api) -> Setup {
    let section = Uuid::now_v7();
    let sentences: Vec<Uuid> = (0..3).map(|_| Uuid::now_v7()).collect();
    let setup = Setup {
        api,
        user: Uuid::now_v7(),
        section,
        sentences,
    };
    setup.texts(&[
        "One of the sentences.",
        "Two of the sentences.",
        "Three of them.",
    ]);
    setup
}

async fn setup() -> Setup {
    setup_with(Api::new().await).await
}

impl Setup {
    fn texts(&self, texts: &[&str]) {
        let pairs: Vec<(Uuid, &str)> = self
            .sentences
            .iter()
            .copied()
            .zip(texts.iter().copied())
            .collect();
        self.api
            .content
            .answer(Ok(transcript(self.section, &pairs)));
    }

    fn path(&self) -> String {
        format!("/api/v1/listening/sections/{}/translations", self.section)
    }

    async fn ask_as(&self, user: Uuid, body: &Value) -> support::Reply {
        self.api
            .post_as(user, &self.path(), body, Some(&Uuid::now_v7().to_string()))
            .await
    }

    async fn ask(&self, body: &Value) -> support::Reply {
        self.ask_as(self.user, body).await
    }

    async fn rows(&self) -> i64 {
        self.api
            .db
            .count("SELECT count(*) FROM sentence_translations")
            .await
    }
}

fn hash(text: &str) -> Vec<u8> {
    Sha256::digest(text.as_bytes()).to_vec()
}

#[tokio::test]
async fn f10_r11_translation_language_default_is_vi() {
    let s = setup().await;
    let ids = json!([s.sentences[0], s.sentences[1]]);
    let reply = s.ask(&json!({"sentence_ids": ids})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["lang"], "vi");
    assert_eq!(
        body["items"],
        json!([
            {"sentence_id": s.sentences[0], "vi": "VI:One of the sentences."},
            {"sentence_id": s.sentences[1], "vi": "VI:Two of the sentences."}])
    );
    assert_eq!(body["unavailable"], json!([]));
    assert_eq!(s.api.ai_media.jobs().len(), 1);
    assert_eq!(s.api.ai_media.jobs()[0].lang.as_str(), "vi");

    let en = s
        .ask(&json!({"sentence_ids": ids, "lang": "en"}))
        .await
        .json();
    assert_eq!(
        en["items"][0],
        json!({"sentence_id": s.sentences[0], "en": "EN:One of the sentences."})
    );
    assert_eq!(s.api.ai_media.jobs().len(), 2);
    assert_eq!(
        s.api.ai_media.jobs()[1].lang.as_str(),
        "en",
        "a cached vi makes a job for en only"
    );

    let both = s.ask(&json!({"sentence_ids": ids, "lang": "both"})).await;
    assert_eq!(both.status, 200);
    assert_eq!(
        both.json()["items"][1],
        json!({"sentence_id": s.sentences[1], "vi": "VI:Two of the sentences.", "en": "EN:Two of the sentences."})
    );
    assert_eq!(s.api.ai_media.jobs().len(), 2, "both is all cached now");
    assert_eq!(s.rows().await, 4);

    let third = s
        .ask(&json!({"sentence_ids": [s.sentences[2]], "lang": "both"}))
        .await;
    assert_eq!(third.status, 200);
    assert_eq!(s.api.ai_media.jobs()[2].lang.as_str(), "both");
    assert_eq!(s.api.ai_media.jobs()[2].sentences.len(), 1);
}

#[tokio::test]
async fn f03_r20_translation_second_ask_uses_the_cache() {
    let s = setup().await;
    let body = json!({"sentence_ids": [s.sentences[0], s.sentences[2]], "lang": "both"});
    let first = s.ask(&body).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let jobs_before = s.api.ai_media.jobs().len();
    let polls_before = s.api.ai_media.polls();
    let second = s.ask(&body).await;
    assert_eq!(second.status, 200);
    assert_eq!(second.json(), first.json());
    assert_eq!(jobs_before, 1);
    assert_eq!(s.api.ai_media.jobs().len(), 1);
    assert_eq!(s.api.ai_media.polls(), polls_before);
    assert_eq!(
        second.header("cache-control").as_deref(),
        Some("private, no-store")
    );
    assert_eq!(
        first.header("cache-control").as_deref(),
        Some("private, no-store")
    );
}

#[tokio::test]
async fn f03_r20_edited_sentence_is_translated_again() {
    let s = setup().await;
    let body = json!({"sentence_ids": [s.sentences[0]]});
    s.ask(&body).await;
    assert_eq!(s.api.ai_media.jobs().len(), 1);
    s.texts(&[
        "One of the sentences, edited.",
        "Two of the sentences.",
        "Three of them.",
    ]);
    let reply = s.ask(&body).await;
    assert_eq!(reply.status, 200);
    assert_eq!(s.api.ai_media.jobs().len(), 2);
    assert_eq!(
        reply.json()["items"][0]["vi"],
        "VI:One of the sentences, edited."
    );
    assert_eq!(s.rows().await, 2, "the old row stays, unused");
}

#[tokio::test]
async fn f03_r20_translation_is_closed_during_an_exam() {
    let s = setup().await;
    let body = json!({"sentence_ids": [s.sentences[0]]});
    assert_eq!(s.ask(&body).await.status, 200);
    let asked = s.api.content.asked().len();
    let jobs = s.api.ai_media.jobs().len();
    s.api.practice.open_exam(&[s.section]);
    s.api.clock.advance(10);
    let reply = s.ask(&body).await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "EXAM_IN_PROGRESS");
    assert_eq!(s.api.content.asked().len(), asked, "no content call");
    assert_eq!(s.api.ai_media.jobs().len(), jobs, "no job");
    assert_eq!(s.api.ai_media.polls(), 1);
    assert_eq!(s.rows().await, 1, "the cache was there and was not served");

    let other = Uuid::now_v7();
    let elsewhere = s
        .api
        .post_as(
            s.user,
            &format!("/api/v1/listening/sections/{other}/translations"),
            &body,
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_ne!(elsewhere.status, 409, "another section is not locked");
}

#[tokio::test]
async fn f03_r20_translation_of_a_section_that_is_not_the_callers_is_404() {
    let s = setup().await;
    s.api.content.answer(Err(ContentError::NotFound));
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 404);
    assert_eq!(reply.code(), "NOT_FOUND");
    assert!(s.api.ai_media.jobs().is_empty());
    assert_eq!(
        s.api.content.asked()[0].0,
        s.user,
        "content is asked for this user"
    );

    s.api.content.answer(Err(ContentError::NoTranscript));
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(
        (reply.status, reply.code().as_str()),
        (404, "NO_TRANSCRIPT")
    );

    s.api.content.answer(Err(ContentError::Unavailable));
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 503);
    assert!(reply.header("retry-after").is_some());
    assert!(s.api.ai_media.jobs().is_empty());
}

#[tokio::test]
async fn f03_r20_translation_unknown_sentence_is_422() {
    let s = setup().await;
    let reply = s
        .ask(&json!({"sentence_ids": [s.sentences[0], Uuid::now_v7()]}))
        .await;
    assert_eq!(reply.status, 422);
    let body = reply.json();
    assert_eq!(body["errors"][0]["field"], "sentence_ids");
    assert_eq!(body["errors"][0]["code"], "UNKNOWN_SENTENCE");
    assert!(s.api.ai_media.jobs().is_empty());
}

#[tokio::test]
async fn f03_r20_translation_job_failed_is_503_and_stores_nothing() {
    let s = setup().await;
    s.api.ai_media.behave(Behaviour::Failed);
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 503, "{}", reply.text());
    assert!(reply.header("retry-after").is_some());
    assert_eq!(s.rows().await, 0);

    s.api
        .ai_media
        .behave(Behaviour::Result(AiMediaError::Unavailable));
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 503);
    assert_eq!(s.rows().await, 0);

    s.api
        .ai_media
        .behave(Behaviour::Create(AiMediaError::Unavailable));
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 503);
    assert!(reply.header("retry-after").is_some());
}

#[tokio::test]
async fn f03_r20_translation_slow_job_is_202_then_200() {
    let s = setup().await;
    s.api.ai_media.behave(Behaviour::Pending);
    let body = json!({"sentence_ids": [s.sentences[0]], "lang": "both"});
    let started = std::time::Instant::now();
    let reply = s.ask(&body).await;
    assert!(started.elapsed() >= Duration::from_millis(700));
    assert_eq!(reply.status, 202, "{}", reply.text());
    assert_eq!(reply.json(), json!({"state": "pending"}));
    assert_eq!(reply.header("retry-after").as_deref(), Some("3"));
    assert_eq!(
        reply.header("cache-control").as_deref(),
        Some("private, no-store")
    );
    assert!(s.api.ai_media.polls() >= 3);
    assert_eq!(s.rows().await, 0);

    s.api.ai_media.behave(Behaviour::Translate);
    let reply = s.ask(&body).await;
    assert_eq!(reply.status, 200);
    assert_eq!(s.rows().await, 2);
    let again = s.ask(&body).await;
    assert_eq!(again.status, 200);
    assert_eq!(s.rows().await, 2, "stored once");
}

#[tokio::test]
async fn f03_r20_translation_quota_is_429() {
    let s = setup().await;
    s.api
        .ai_media
        .behave(Behaviour::Create(AiMediaError::QuotaExceeded {
            retry_after: Duration::from_secs(30),
        }));
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 429);
    assert_eq!(reply.header("retry-after").as_deref(), Some("30"));
    assert_eq!(reply.code(), "RATE_LIMITED");
    assert_eq!(s.rows().await, 0);
}

#[tokio::test]
async fn f03_r20_translation_unanswered_sentence_is_listed_as_unavailable() {
    let s = setup().await;
    s.api.ai_media.behave(Behaviour::Skip(vec![s.sentences[1]]));
    let reply = s
        .ask(&json!({"sentence_ids": [s.sentences[0], s.sentences[1]]}))
        .await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["unavailable"], json!([s.sentences[1]]));
    assert_eq!(s.rows().await, 1);

    s.api.ai_media.behave(Behaviour::Empty);
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[1]]})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["items"], json!([]));
    assert_eq!(reply.json()["unavailable"], json!([s.sentences[1]]));
}

#[tokio::test]
async fn f03_r20_translation_user_a_cannot_read_user_b_rows() {
    let s = setup().await;
    let other = Uuid::now_v7();
    let text = "One of the sentences.";
    sqlx::query(
        "INSERT INTO sentence_translations (user_id, sentence_id, lang, text_hash, body, created_at) \
         VALUES ($1, $2, 'vi', $3, 'BEE-ONLY', now())",
    )
    .bind(other)
    .bind(s.sentences[0])
    .bind(hash(text))
    .execute(&s.api.db.pool)
    .await
    .unwrap();
    let body = json!({"sentence_ids": [s.sentences[0]]});
    let mine = s.ask(&body).await;
    assert_eq!(mine.json()["items"][0]["vi"], "VI:One of the sentences.");
    assert_eq!(s.api.ai_media.jobs().len(), 1);
    assert_eq!(s.api.ai_media.jobs()[0].user_id, s.user);
    assert!(!mine.text().contains("BEE-ONLY"));
    let theirs = s.ask_as(other, &body).await;
    assert_eq!(theirs.json()["items"][0]["vi"], "BEE-ONLY");
    assert_eq!(
        s.api.ai_media.jobs().len(),
        1,
        "their row was served from the cache"
    );
    assert_eq!(s.rows().await, 2);
}

#[tokio::test]
async fn f03_r20_translation_body_is_strict() {
    let s = setup().await;
    let id = s.sentences[0];
    let many: Vec<Uuid> = (0..21).map(|_| Uuid::now_v7()).collect();
    let cases: Vec<(Value, &str, &str)> = vec![
        (
            json!({"sentence_ids": [id], "extra": 1}),
            "extra",
            "UNKNOWN_FIELD",
        ),
        (json!({"sentence_ids": [id], "lang": 3}), "lang", "INVALID"),
        (
            json!({"sentence_ids": [id], "lang": "fr"}),
            "lang",
            "INVALID",
        ),
        (json!({"sentence_ids": []}), "sentence_ids", "INVALID"),
        (json!({"sentence_ids": many}), "sentence_ids", "INVALID"),
        (json!({"sentence_ids": [id, id]}), "sentence_ids", "INVALID"),
        (
            json!({"sentence_ids": ["not-a-uuid"]}),
            "sentence_ids",
            "INVALID",
        ),
        (json!({}), "sentence_ids", "REQUIRED"),
    ];
    for (body, field, code) in cases {
        let reply = s.ask(&body).await;
        assert_eq!(reply.status, 422, "{body}: {}", reply.text());
        let errors = reply.json()["errors"].clone();
        assert!(
            errors
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["field"] == field && e["code"] == code),
            "{body}: {errors}"
        );
    }
    let missing_key = s
        .api
        .post_as(s.user, &s.path(), &json!({"sentence_ids": [id]}), None)
        .await;
    assert_eq!(missing_key.status, 400);
    assert_eq!(missing_key.code(), "IDEMPOTENCY_KEY_REQUIRED");
    let bad_section = s
        .api
        .post_as(
            s.user,
            "/api/v1/listening/sections/nope/translations",
            &json!({"sentence_ids": [id]}),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(bad_section.status, 400);
    assert!(s.api.ai_media.jobs().is_empty());
    assert_eq!(s.rows().await, 0);
}

#[tokio::test]
async fn f03_r20_translation_row_cap_per_user() {
    let s = setup().await;
    sqlx::query(
        "INSERT INTO sentence_translations (user_id, sentence_id, lang, text_hash, body, created_at) \
         SELECT $1, gen_random_uuid(), 'vi', sha256(g::text::bytea), 'x', now() \
         FROM generate_series(1, 20000) g",
    )
    .bind(s.user)
    .execute(&s.api.db.pool)
    .await
    .unwrap();
    assert_eq!(s.rows().await, 20_000);
    let reply = s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["items"][0]["vi"], "VI:One of the sentences.");
    assert_eq!(s.rows().await, 20_000, "no new row");
}

#[tokio::test]
async fn f03_r20_translation_without_ai_media_url_is_503() {
    let s = setup_with(Api::without_ai_media().await).await;
    let ids = json!([s.sentences[0]]);
    let reply = s.ask(&json!({"sentence_ids": ids})).await;
    assert_eq!(reply.status, 503, "{}", reply.text());
    assert!(reply.header("retry-after").is_some());
    sqlx::query(
        "INSERT INTO sentence_translations (user_id, sentence_id, lang, text_hash, body, created_at) \
         VALUES ($1, $2, 'vi', $3, 'CACHED', now())",
    )
    .bind(s.user)
    .bind(s.sentences[0])
    .bind(hash("One of the sentences."))
    .execute(&s.api.db.pool)
    .await
    .unwrap();
    let cached = s.ask(&json!({"sentence_ids": ids})).await;
    assert_eq!(cached.status, 200);
    assert_eq!(cached.json()["items"][0]["vi"], "CACHED");
}

#[tokio::test]
async fn f03_r20_the_job_asks_only_for_the_missing_sentences_with_a_stable_dedupe_key() {
    let s = setup().await;
    s.ask(&json!({"sentence_ids": [s.sentences[0]]})).await;
    s.api.ai_media.behave(Behaviour::Pending);
    let ids = json!([s.sentences[0], s.sentences[1], s.sentences[2]]);
    s.ask(&json!({"sentence_ids": ids})).await;
    s.ask(&json!({"sentence_ids": [s.sentences[2], s.sentences[1], s.sentences[0]]}))
        .await;
    let jobs = s.api.ai_media.jobs();
    assert_eq!(jobs.len(), 3);
    assert_eq!(jobs[1].sentences.len(), 2);
    assert!(jobs[1].sentences.iter().all(|x| x.id != s.sentences[0]));
    assert_eq!(jobs[1].section_id, s.section);
    assert_eq!(
        jobs[1].dedupe_key, jobs[2].dedupe_key,
        "same sentences, same key"
    );
    assert!(
        jobs[1]
            .dedupe_key
            .starts_with(&format!("translate:{}:{}:vi:", s.user, s.section))
    );
    assert_ne!(jobs[0].dedupe_key, jobs[1].dedupe_key);
    assert_ne!(jobs[1].idempotency_key, jobs[2].idempotency_key);
}
