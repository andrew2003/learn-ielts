//! The owner corrects the transcript of a section (F03-R05): who may, what is kept, and what a
//! re-run of the import leaves alone.
#![cfg(test)]

use crate::support;

use content::domain::tree::{
    AudioFile, SectionContent, Sentence, Transcript, TranscriptSource, Word,
};
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, listening_content, patch};
use uuid::Uuid;

struct Fixture {
    api: Api,
    owner: Caller,
    section_id: Uuid,
    version_id: Uuid,
    audio: Vec<AudioFile>,
}

fn word(text: &str, start_ms: i32, end_ms: i32, confidence: f32) -> Word {
    Word {
        text: text.to_owned(),
        start_ms,
        end_ms,
        confidence: Some(confidence),
    }
}

fn sentence(text: &str, start_ms: i32, end_ms: i32, words: Vec<Word>) -> Sentence {
    Sentence {
        text: text.to_owned(),
        speaker: None,
        start_ms: Some(start_ms),
        end_ms: Some(end_ms),
        underlined: false,
        words,
    }
}

fn stt_sentences() -> Vec<Sentence> {
    vec![
        sentence(
            "Good morning everyone.",
            1_000,
            4_000,
            vec![
                word("Good", 1_000, 1_500, 0.59),
                word("morning", 1_500, 2_500, 0.60),
                word("everyone.", 2_500, 4_000, 0.95),
            ],
        ),
        sentence(
            "Please sit.",
            9_000,
            10_000,
            vec![
                word("Please", 9_000, 9_500, 0.9),
                word("sit.", 9_500, 10_000, 0.4),
            ],
        ),
    ]
}

fn content_of(files: &[(i32, Uuid)]) -> SectionContent {
    let mut content = listening_content(&TreeSpec::default(), files);
    for audio in &mut content.audio {
        audio.duration_ms = Some(100_000);
    }
    content.transcripts = vec![
        Transcript {
            part: 1,
            source: TranscriptSource::Stt,
            revision: 1,
            sentences: stt_sentences(),
        },
        Transcript {
            part: 2,
            source: TranscriptSource::Book,
            revision: 1,
            sentences: vec![sentence("From the book.", 1_000, 2_000, Vec::new())],
        },
    ];
    content
}

async fn fixture() -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let mut files = Vec::new();
    for part in 1..=2 {
        files.push((
            part,
            api.db.insert_audio_file(owner.user_id, "part.wav").await,
        ));
    }
    let content = content_of(&files);
    let audio = content.audio.clone();
    let spec = TreeSpec::default();
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Corrections", &spec),
            &content,
            files,
        )
        .await;
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner.user_id, seeded.version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(seeded.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let section_id: Uuid = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(seeded.test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    Fixture {
        api,
        owner,
        section_id,
        version_id: seeded.version_id,
        audio,
    }
}

fn path(fx: &Fixture) -> String {
    format!("/api/v1/sections/{}/transcript", fx.section_id)
}

async fn read_as(fx: &Fixture, caller: Caller) -> Reply {
    fx.api.send(fx.api.as_user(get(&path(fx)), caller)).await
}

async fn read(fx: &Fixture) -> Reply {
    read_as(fx, fx.owner).await
}

async fn edit_with(fx: &Fixture, caller: Caller, if_match: &str, key: &str, body: &Value) -> Reply {
    fx.api
        .send(
            fx.api.as_user(
                patch(&path(fx))
                    .header("If-Match", if_match)
                    .header("Idempotency-Key", key)
                    .json(body),
                caller,
            ),
        )
        .await
}

async fn edit(fx: &Fixture, if_match: &str, body: &Value) -> Reply {
    edit_with(fx, fx.owner, if_match, &Uuid::now_v7().to_string(), body).await
}

async fn learner_view(fx: &Fixture) -> Value {
    let reply = fx
        .api
        .send(fx.api.as_service(
            get(&format!(
                "/internal/v1/sections/{}/transcript?user_id={}&audio=false",
                fx.section_id, fx.owner.user_id
            )),
            "learning",
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn sentence_of(body: &Value, part: i64, seq: usize) -> Value {
    body["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["part"] == part)
        .unwrap()["sentences"][seq]
        .clone()
}

fn flags(sentence: &Value) -> Vec<bool> {
    sentence["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["low_confidence"].as_bool().unwrap())
        .collect()
}

#[tokio::test]
async fn f03_r05_doubtful_words_are_flagged_for_the_learner() {
    let fx = fixture().await;
    let reply = read(&fx).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("etag").as_deref(), Some("W/\"0\""));
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    let body = reply.json();
    assert_eq!(body["revision"], 0);
    let first = sentence_of(&body, 1, 0);
    assert_eq!(first["source"], "stt");
    assert_eq!(flags(&first), [true, false, false]);
    assert_eq!(body["parts"][0]["source"], "stt");
    assert_eq!(body["parts"][1]["source"], "book");

    let served = learner_view(&fx).await;
    let words = &served["sentences"][0]["words"];
    assert_eq!(words[0]["low_confidence"], true);
    assert_eq!(words[1]["low_confidence"], false);
}

#[tokio::test]
async fn f03_r05_correction_has_priority_over_stt() {
    let fx = fixture().await;
    let reply = edit(
        &fx,
        "W/\"0\"",
        &json!({"ops": [{"op": "edit_sentence", "part": 1, "seq": 0, "text": "Good mourning everyone."}]}),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("etag").as_deref(), Some("W/\"2\""));
    let body = reply.json();
    assert_eq!(body["parts"][0]["source"], "user");
    let first = sentence_of(&body, 1, 0);
    assert_eq!(first["text"], "Good mourning everyone.");
    assert_eq!(first["source"], "user");
    assert_eq!(flags(&first), [false, false, false]);
    let second = sentence_of(&body, 1, 1);
    assert_eq!(second["source"], "stt");
    assert_eq!(second["text"], "Please sit.");
    assert_eq!(flags(&second), [false, true]);
    assert_eq!(body["parts"][1]["source"], "book");

    let served = learner_view(&fx).await;
    assert_eq!(served["sentences"][0]["text"], "Good mourning everyone.");
    assert_eq!(served["sentences"][0]["words"][0]["low_confidence"], false);
    assert_eq!(
        fx.api
            .db
            .count("SELECT count(*) FROM transcripts WHERE source = 'stt'")
            .await,
        1
    );
}

#[tokio::test]
async fn f03_r05_correction_survives_a_rerun() {
    let fx = fixture().await;
    let reply = edit(
        &fx,
        "W/\"0\"",
        &json!({"ops": [{"op": "edit_sentence", "part": 1, "seq": 0, "text": "Hello there everyone."}]}),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());

    let rerun = content::driver::merge::Merge {
        audio: fx.audio.clone(),
        transcripts: vec![Transcript {
            part: 1,
            source: TranscriptSource::Stt,
            revision: 1,
            sentences: vec![sentence("Brand new words.", 1_000, 4_000, Vec::new())],
        }],
        ..content::driver::merge::Merge::default()
    };
    let mut tx = fx.api.db.pool.begin().await.unwrap();
    content::driver::merge::apply(&mut tx, fx.api.db.ctx(), fx.version_id, &rerun)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let stt_text: String = sqlx::query_scalar(
        "SELECT s.text FROM transcript_sentences s JOIN transcripts t ON t.id = s.transcript_id \
         WHERE t.source = 'stt' AND t.part = 1",
    )
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(stt_text, "Brand new words.");
    let after = read(&fx).await.json();
    assert_eq!(after["parts"][0]["source"], "user");
    assert_eq!(sentence_of(&after, 1, 0)["text"], "Hello there everyone.");
    assert_eq!(sentence_of(&after, 1, 1)["text"], "Please sit.");
    assert_eq!(
        learner_view(&fx).await["sentences"][0]["text"],
        "Hello there everyone."
    );
}

#[tokio::test]
async fn f03_r05_edit_keeps_or_spreads_times() {
    let fx = fixture().await;
    let reply = edit(
        &fx,
        "W/\"0\"",
        &json!({"ops": [
            {"op": "edit_sentence", "part": 1, "seq": 0, "text": "Good mourning everybody."},
            {"op": "edit_sentence", "part": 1, "seq": 1, "text": "Please do sit down now."}]}),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    let times = |s: &Value| -> Vec<(i64, i64)> {
        s["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| {
                (
                    w["start_ms"].as_i64().unwrap(),
                    w["end_ms"].as_i64().unwrap(),
                )
            })
            .collect()
    };
    let first = sentence_of(&body, 1, 0);
    assert_eq!(
        times(&first),
        [(1_000, 1_500), (1_500, 2_500), (2_500, 4_000)]
    );
    let second = sentence_of(&body, 1, 1);
    assert_eq!(
        times(&second),
        [
            (9_000, 9_200),
            (9_200, 9_400),
            (9_400, 9_600),
            (9_600, 9_800),
            (9_800, 10_000)
        ]
    );
    assert_eq!(
        (second["start_ms"].clone(), second["end_ms"].clone()),
        (json!(9_000), json!(10_000))
    );
}

#[tokio::test]
async fn f03_r05_confirm_sentence_clears_doubt() {
    let fx = fixture().await;
    let reply = edit(
        &fx,
        "W/\"0\"",
        &json!({"ops": [{"op": "confirm_sentence", "part": 1, "seq": 1}]}),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let second = sentence_of(&reply.json(), 1, 1);
    assert_eq!(second["text"], "Please sit.");
    assert_eq!(second["source"], "user");
    assert_eq!(flags(&second), [false, false]);
}

#[tokio::test]
async fn f03_r05_correction_refusals() {
    let fx = fixture().await;
    let ops = json!({"ops": [{"op": "confirm_sentence", "part": 1, "seq": 0}]});
    let stranger = Caller::new();
    let denied = edit_with(&fx, stranger, "W/\"0\"", &Uuid::now_v7().to_string(), &ops).await;
    let unknown = fx
        .api
        .send(
            fx.api.as_user(
                patch(&format!("/api/v1/sections/{}/transcript", Uuid::now_v7()))
                    .header("If-Match", "W/\"0\"")
                    .header("Idempotency-Key", &Uuid::now_v7().to_string())
                    .json(&ops),
                stranger,
            ),
        )
        .await;
    assert_eq!(denied.status, 404);
    assert_eq!(denied.without_trace(), unknown.without_trace());
    assert_eq!(read_as(&fx, stranger).await.status, 404);

    let good = edit(&fx, "W/\"0\"", &ops).await;
    assert_eq!(good.status, 200, "{}", good.text());
    assert_eq!(edit(&fx, "W/\"0\"", &ops).await.status, 412);

    let current = read(&fx).await.header("etag").unwrap();
    for body in [
        json!({"ops": [{"op": "edit_sentence", "part": 1, "seq": 0, "text": "  "}]}),
        json!({"ops": [{"op": "edit_sentence", "part": 1, "seq": 9, "text": "ok"}]}),
        json!({"ops": [{"op": "confirm_sentence", "part": 3, "seq": 0}]}),
        json!({"ops": (0..51).map(|_| json!({"op": "confirm_sentence", "part": 1, "seq": 0})).collect::<Vec<_>>()}),
        json!({"ops": [{"op": "edit_sentence", "part": 1, "seq": 0, "text": "x".repeat(1001)}]}),
    ] {
        let reply = edit(&fx, &current, &body).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
    }
    assert_eq!(
        read(&fx).await.header("etag").as_deref(),
        Some(current.as_str())
    );

    let no_key = fx
        .api
        .send(fx.api.as_user(
            patch(&path(&fx)).header("If-Match", &current).json(&ops),
            fx.owner,
        ))
        .await;
    assert_eq!(no_key.status, 400);
    let no_match = fx
        .api
        .send(
            fx.api.as_user(
                patch(&path(&fx))
                    .header("Idempotency-Key", &Uuid::now_v7().to_string())
                    .json(&ops),
                fx.owner,
            ),
        )
        .await;
    assert_eq!(no_match.status, 400);

    let key = Uuid::now_v7().to_string();
    let first = edit_with(&fx, fx.owner, &current, &key, &ops).await;
    let again = edit_with(&fx, fx.owner, &current, &key, &ops).await;
    assert_eq!(first.status, 200);
    assert_eq!(again.status, 200);
    assert_eq!(first.json(), again.json());
    let after = read(&fx).await.header("etag").unwrap();
    assert_ne!(after, current);
    let sum = |tag: &str| -> i32 {
        tag.trim_start_matches("W/\"")
            .trim_end_matches('"')
            .parse()
            .unwrap()
    };
    assert_eq!(sum(&after) - sum(&current), 1);
}

#[tokio::test]
async fn f03_r05_a_section_with_no_transcript_answers_no_transcript() {
    let fx = fixture().await;
    sqlx::query("DELETE FROM transcripts")
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    let reply = read(&fx).await;
    assert_eq!(reply.status, 404);
    assert_eq!(reply.code(), "NO_TRANSCRIPT");
}

#[test]
fn f03_r05_the_origin_migration_passes_the_lint() {
    let sql = include_str!("../migrations/20261219000001_content_transcript_origin.sql");
    assert_eq!(
        common::db::lint::check_contents(
            common::db::Service::Content,
            "20261219000001_content_transcript_origin.sql",
            sql
        ),
        vec![]
    );
}
