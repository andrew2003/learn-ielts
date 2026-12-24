//! The offline pack (F13-R02, F13-R11).

use std::time::Instant;

use learning::practice::ActiveExam;
use learning::store::grammar::{self, PutMastery};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::cards::{api, patch, path, post, read};
use crate::support::grammar_sessions::{self as sessions, TOPIC};
use crate::support::vocab::card;
use crate::support::{Api, Reply};

const PACK: &str = "/api/v1/sync/pack";
const CHANGES: &str = "/api/v1/sync/changes";

async fn pack(api: &Api, user: Uuid) -> Reply {
    let reply = api.get_as(user, PACK).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply
}

async fn matching(api: &Api, user: Uuid, etag: &str) -> Reply {
    let claims = common::auth::InternalClaims::for_service(
        "gateway",
        &Uuid::now_v7().to_string(),
        api.now(),
    )
    .with_user(
        user,
        Uuid::now_v7(),
        Uuid::now_v7(),
        vec![common::auth::Role::Learner],
        vec![],
    );
    api.send(
        axum::http::Request::get(PACK)
            .header("X-Internal-Auth", api.internal_key.sign(&claims).unwrap())
            .header("If-None-Match", etag)
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await
}

fn headwords(body: &Value) -> Vec<String> {
    body["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["headword"].as_str().unwrap().to_owned())
        .collect()
}

/// `count` cards of the learner named `{name}{n}`, the first `due` of them reviewed before and
/// due `n` minutes after `from`.
async fn many(api: &Api, user: Uuid, name: &str, count: i32, due: i32, from: OffsetDateTime) {
    sqlx::query(
        "WITH made AS (\
             INSERT INTO cards (id, user_id, headword, headword_key, meaning_key, meaning_en, \
             created_at, updated_at) \
             SELECT gen_random_uuid(), $1, $2 || n, $2 || n, 'text:' || n, 'meaning', \
             $3::timestamptz + make_interval(secs => n), $3 \
             FROM generate_series(1, $4::int) AS n RETURNING id, user_id, headword) \
         INSERT INTO card_memories (card_id, memory, user_id, enabled, due_at, reps) \
         SELECT id, memory, user_id, memory <> 'use', \
         CASE WHEN substr(headword, length($2) + 1)::int <= $5 AND memory = 'read' \
              THEN $3 + make_interval(mins => substr(headword, length($2) + 1)::int) END, \
         CASE WHEN substr(headword, length($2) + 1)::int <= $5 AND memory = 'read' THEN 1 ELSE 0 END \
         FROM made CROSS JOIN (VALUES ('read'), ('listen'), ('use')) AS m(memory)",
    )
    .bind(user)
    .bind(name)
    .bind(from)
    .bind(count)
    .bind(due)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn f13_r02_pack_bounds_etag_and_exam_lock() {
    let api = api().await;
    let user = Uuid::now_v7();
    many(&api, user, "due", 3, 3, api.now() - Duration::days(1)).await;
    many(&api, user, "new", 202, 0, api.now() - Duration::days(9)).await;
    many(
        &api,
        Uuid::now_v7(),
        "theirs",
        2,
        2,
        api.now() - Duration::days(30),
    )
    .await;
    sqlx::query("UPDATE cards SET state = 'known' WHERE headword = 'new1'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE cards SET deleted_at = now() WHERE headword = 'new2'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE cards SET kind = 'collocation' WHERE headword = 'new3'")
        .execute(&api.db.pool)
        .await
        .unwrap();

    let first = pack(&api, user).await;
    let body = first.json();
    let words = headwords(&body);
    assert_eq!(words.len(), 200);
    // The nearest due date first, then the cards never reviewed, oldest first.
    assert_eq!(words[0..5], ["due1", "due2", "due3", "new4", "new5"]);
    assert_eq!(body["grammar"], json!([]));
    assert_eq!(body["errors"], json!([]));
    assert!(body["generated_at"].is_string());
    let etag = first.header("ETag").unwrap();

    // `cursor` is where the change feed continues from.
    let cursor = body["cursor"].as_str().unwrap();
    let after = api.get_as(user, &format!("{CHANGES}?since={cursor}")).await;
    assert_eq!(after.json()["changes"], json!([]), "{}", after.text());

    api.clock.advance(3600);
    let same = matching(&api, user, &etag).await;
    assert_eq!(same.status, 304, "{}", same.text());
    assert!(same.bytes.is_empty());
    assert_eq!(same.header("ETag"), Some(etag.clone()));
    assert_eq!(matching(&api, user, "\"other\"").await.status, 200);

    let held = body["cards"][0].clone();
    patch(
        &api,
        user,
        &path(&held),
        &json!({"ops": [{"field": "note", "base_revision": 0, "value": "n"}]}),
    )
    .await;
    let changed = matching(&api, user, &etag).await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_ne!(changed.header("ETag"), Some(etag));
    assert_eq!(changed.json()["cards"][0], read(&api, user, &held).await);

    api.practice.answer(Ok(ActiveExam {
        attempt_id: Some(Uuid::now_v7()),
        section_ids: vec![Uuid::now_v7()],
    }));
    api.clock.advance(10);
    let closed = [
        api.get_as(user, PACK).await,
        api.get_as(user, CHANGES).await,
        post(
            &api,
            user,
            CHANGES,
            &json!({"ops": [{"op": "card_delete", "op_id": Uuid::now_v7(), "at": "2026-01-01T00:00:00Z",
                "card_id": Uuid::now_v7(), "base_revision": 1}]}),
        )
        .await,
    ];
    for reply in closed {
        assert_eq!(
            (reply.status, reply.code()),
            (409, "EXAM_IN_PROGRESS".to_owned())
        );
    }
}

#[tokio::test]
async fn f13_r02_the_pack_carries_the_sound_of_its_cards() {
    let api = api().await;
    let user = Uuid::now_v7();
    many(&api, user, "word", 60, 60, api.now() - Duration::days(1)).await;
    sqlx::query(
        "INSERT INTO card_audio (card_id, user_id, accent, audio_id, state, next_at) \
         SELECT id, user_id, a.accent, gen_random_uuid(), 'ready', now() \
         FROM cards CROSS JOIN (VALUES ('british'), ('american')) AS a(accent)",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();

    let first = pack(&api, user).await;
    let body = first.json();
    for card in body["cards"].as_array().unwrap() {
        for name in ["audio_uk_url", "audio_us_url"] {
            assert!(
                card[name]
                    .as_str()
                    .unwrap()
                    .starts_with("https://media.test/"),
                "{card}"
            );
        }
    }
    // `ai-media` takes at most 100 sounds at once.
    let calls = api.ai_media.link_calls();
    assert!(calls.len() > 1);
    assert!(calls.iter().all(|(_, ids)| ids.len() <= 100));

    // The same sounds keep the same tag; a new sound changes it.
    let etag = first.header("ETag").unwrap();
    assert_eq!(matching(&api, user, &etag).await.status, 304);
    sqlx::query("UPDATE card_audio SET audio_id = gen_random_uuid() WHERE accent = 'british'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(matching(&api, user, &etag).await.status, 200);

    let feed = api.get_as(user, CHANGES).await.json();
    assert!(
        feed["changes"][0]["card"]["audio_uk_url"].is_string(),
        "{feed}"
    );
}

#[tokio::test]
async fn f13_r02_pack_holds_the_grammar_and_the_errors() {
    let api = api().await;
    let user = Uuid::now_v7();
    sessions::course(&api, &sessions::EIGHT_AND_FOUR).await;
    let mut conn = api.db.pool.acquire().await.unwrap();
    grammar::put_mastery(
        &mut conn,
        user,
        &PutMastery {
            topic_code: TOPIC,
            level: learning::grammar::Mastery::Learning,
            review_stage: 0,
            next_review_at: Some(api.now()),
        },
        api.now(),
    )
    .await
    .unwrap();
    drop(conn);
    let pattern = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status, status_changed_at, \
         first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', 'FORM_COMPLETION', 'SPELLING', 'new', $3, $3, $3, $3, $3)",
    )
    .bind(pattern)
    .bind(user)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO error_instances (id, user_id, pattern_id, skill, attempt_id, question_id, \
         question_number, part, test_id, section_id, question_type, mode, given, correct, cause, \
         occurred_at, created_at, updated_at) \
         VALUES ($1, $2, $3, 'listening', $4, $5, 3, 1, $6, $7, 'form_completion', 'practice', \
         '\"ten\"'::jsonb, '[\"nine\"]'::jsonb, 'SPELLING', $8, $8, $8)",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .bind(pattern)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();

    let first = pack(&api, user).await;
    let body = first.json();
    let topic = &body["grammar"][0];
    assert_eq!(body["grammar"].as_array().unwrap().len(), 1);
    assert_eq!(topic["topic_code"], TOPIC);
    let lesson = api
        .get_as(user, &format!("/api/v1/grammar/topics/{TOPIC}/lesson"))
        .await
        .json();
    assert_eq!(topic["lesson"], lesson);
    let exercises = topic["exercises"].as_array().unwrap();
    assert_eq!(exercises.len(), 12);
    for exercise in exercises {
        let mut fields: Vec<&str> = exercise
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            [
                "accepted",
                "exercise_id",
                "explanation",
                "instruction",
                "kind",
                "options",
                "origin",
                "pieces",
                "text"
            ]
        );
        assert_ne!(exercise["kind"], "own_sentence");
        assert!(!exercise["accepted"].as_array().unwrap().is_empty());
    }
    let detail = api
        .get_as(user, &format!("/api/v1/error-patterns/{pattern}"))
        .await
        .json();
    assert_eq!(body["errors"], json!([detail]));

    // The order of the choices does not change from one call to the next.
    let etag = first.header("ETag").unwrap();
    assert_eq!(pack(&api, user).await.json()["grammar"], body["grammar"]);
    assert_eq!(matching(&api, user, &etag).await.status, 304);

    // Someone else has none of it.
    let other = pack(&api, Uuid::now_v7()).await.json();
    assert_eq!(
        (&other["cards"], &other["grammar"], &other["errors"]),
        (&json!([]), &json!([]), &json!([]))
    );
}

/// Counts the statements sqlx logs on this thread.
#[derive(Clone, Default)]
struct Statements(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Statements {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if event.metadata().target() == "sqlx::query" {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

#[tokio::test]
#[ignore = "measures time; run by hand"]
async fn t5_20_measure_pack_and_changes() {
    use tracing_subscriber::layer::SubscriberExt;

    let api = api().await;
    let user = Uuid::now_v7();
    let started = Instant::now();
    many(
        &api,
        user,
        "word",
        2000,
        1500,
        api.now() - Duration::days(2),
    )
    .await;
    println!("2,000 cards written in {:?}", started.elapsed());

    let statements = Statements::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(statements.clone()));
    for (name, path) in [
        ("pack", PACK.to_owned()),
        ("changes, first page of 200", format!("{CHANGES}?limit=200")),
    ] {
        statements.0.store(0, std::sync::atomic::Ordering::SeqCst);
        let started = Instant::now();
        let reply = api.get_as(user, &path).await;
        let taken = started.elapsed();
        assert_eq!(reply.status, 200, "{}", reply.text());
        println!(
            "{name}: {taken:?}, {} statements, {} bytes",
            statements.0.load(std::sync::atomic::Ordering::SeqCst),
            reply.bytes.len()
        );
    }
    let mut since = String::new();
    let mut pages = 0;
    let started = Instant::now();
    loop {
        let page = api
            .get_as(user, &format!("{CHANGES}?limit=200{since}"))
            .await
            .json();
        pages += 1;
        since = format!("&since={}", page["next"].as_str().unwrap());
        if page["has_more"] == false {
            break;
        }
    }
    println!("all {pages} pages of changes: {:?}", started.elapsed());

    // One small card to check the helpers still agree with the feed.
    let extra = card(&api.db.pool, user, "zzz").await;
    let page = api
        .get_as(user, &format!("{CHANGES}?limit=200{since}"))
        .await
        .json();
    assert_eq!(page["changes"][0]["card"]["id"], json!(extra));
}
