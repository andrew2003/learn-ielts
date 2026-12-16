#![cfg(test)]

use crate::support;

use content::domain::tree::{Evidence, Sentence, Transcript, TranscriptSource};
use serde_json::{Value, json};
use support::{Api, Caller, SeedTest, TreeSpec, listening_content, op_id};
use uuid::Uuid;

struct Fixture {
    api: Api,
    owner: Caller,
    import: Uuid,
    version: Uuid,
}

fn sentence(start: i32, end: i32, speaker: Option<&str>) -> Sentence {
    Sentence {
        text: "text".to_owned(),
        speaker: speaker.map(str::to_owned),
        start_ms: Some(start),
        end_ms: Some(end),
        underlined: false,
        words: Vec::new(),
    }
}

fn tight(speaker: Option<&str>) -> Vec<Sentence> {
    vec![
        sentence(1_000, 3_000, speaker),
        sentence(5_000, 8_000, speaker),
        sentence(10_000, 12_000, speaker),
    ]
}

fn transcript(part: i32, sentences: Vec<Sentence>) -> Transcript {
    Transcript {
        part,
        source: TranscriptSource::Stt,
        revision: 1,
        sentences,
    }
}

fn evidence(start: i32) -> Evidence {
    Evidence {
        text: "evidence".to_owned(),
        start_ms: Some(start),
        end_ms: Some(start + 1_000),
        align_score: None,
        page_number: None,
        bbox: None,
        sentence_seqs: Vec::new(),
    }
}

/// Part 1: a 25 s pause before its first evidence. Part 2: 2 s gaps. Part 3: no evidence marks.
/// Part 4: no transcript. `speaker` is the speaker of every sentence of part 2.
async fn fixture(speaker: Option<&str>) -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let import = api.import_in_preview(owner).await;
    let spec = TreeSpec::default();
    let mut files = Vec::new();
    for part in 1..=4 {
        files.push((part, api.db.insert_audio_file(owner.user_id, "p.wav").await));
    }
    let mut content = listening_content(&spec, &files);
    for group in &mut content.groups {
        for question in &mut group.questions {
            match question.number {
                1 => question.evidence = Some(evidence(40_000)),
                11 => question.evidence = Some(evidence(11_000)),
                31 => question.evidence = Some(evidence(11_000)),
                _ => {}
            }
        }
    }
    content.transcripts = vec![
        transcript(
            1,
            vec![
                sentence(1_000, 3_000, Some("A")),
                sentence(28_000, 30_000, Some("A")),
            ],
        ),
        transcript(2, tight(speaker)),
        transcript(3, tight(Some("A"))),
    ];
    let mut seed = SeedTest::new("Draft", &spec);
    seed.import_id = Some(import);
    let seeded = api
        .seed_content(owner.user_id, &seed, &content, files)
        .await;
    api.clock.advance(60);
    Fixture {
        api,
        owner,
        import,
        version: seeded.version_id,
    }
}

impl Fixture {
    async fn read(&self) -> support::Reply {
        self.api
            .section_get(self.owner, self.import, "listening")
            .await
    }

    async fn patch(&self, ops: Value) -> support::Reply {
        let tag = self.read().await.header("etag").unwrap();
        self.api
            .section_patch(self.owner, self.import, "listening", Some(&tag), &ops)
            .await
    }

    async fn revision(&self) -> i32 {
        self.read().await.json()["revision"].as_i64().unwrap() as i32
    }
}

fn hints(preview: &Value) -> Vec<Value> {
    preview["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|warning| warning["code"] == "NO_READING_TIME")
        .cloned()
        .collect()
}

fn silence_op(part: i64, at: i64, duration: i64) -> Value {
    json!({"op": "insert_silence", "op_id": op_id(), "part": part, "at_ms": at, "duration_ms": duration})
}

fn dismiss_op(part: i64) -> Value {
    json!({"op": "dismiss_hint", "op_id": op_id(), "part": part, "code": "NO_READING_TIME"})
}

#[tokio::test]
async fn f03_r08_a_part_with_a_long_pause_gets_no_hint_and_a_part_without_gets_one() {
    let fx = fixture(Some("A")).await;
    let found = hints(&fx.read().await.json());
    assert_eq!(
        found,
        vec![json!({
            "code": "NO_READING_TIME",
            "part": 2,
            "suggestion": {"op": "insert_silence", "at_ms": 1000, "duration_ms": 30000}
        })]
    );

    let without_speaker = fixture(None).await;
    let found = hints(&without_speaker.read().await.json());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["part"], 2);
    assert_eq!(found[0]["suggestion"]["at_ms"], 8_000);
    assert_eq!(found[0]["suggestion"]["duration_ms"], 30_000);
    assert!(found[0].get("question").is_none());
}

#[tokio::test]
async fn f03_r08_accepting_the_suggestion_removes_the_hint_and_undo_brings_it_back() {
    let fx = fixture(Some("A")).await;
    let short = fx.patch(json!([silence_op(2, 1_000, 10_000)])).await;
    assert_eq!(short.status, 200, "{}", short.text());
    assert_eq!(hints(&short.json()).len(), 1, "10 s is not enough time");
    fx.api.section_undo(fx.owner, fx.import, "listening").await;

    let preview = fx.read().await.json();
    let suggestion = hints(&preview)[0]["suggestion"].clone();
    let accepted = fx
        .patch(json!([silence_op(
            2,
            suggestion["at_ms"].as_i64().unwrap(),
            suggestion["duration_ms"].as_i64().unwrap()
        )]))
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    assert!(hints(&accepted.json()).is_empty());
    let undone = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    assert_eq!(hints(&undone.json()).len(), 1);
}

#[tokio::test]
async fn f03_r08_dismissing_hides_it_and_undo_shows_it_again() {
    let fx = fixture(Some("A")).await;
    let before = fx.read().await.json();
    let revision = fx.revision().await;
    let dismissed = fx.patch(json!([dismiss_op(2)])).await;
    assert_eq!(dismissed.status, 200, "{}", dismissed.text());
    let after = dismissed.json();
    assert!(hints(&after).is_empty());
    assert_eq!(after["parts"], before["parts"], "the plan is unchanged");
    assert_eq!(after["revision"], revision + 1);
    assert!(hints(&fx.read().await.json()).is_empty());

    let again = fx.patch(json!([dismiss_op(2)])).await;
    assert_eq!(again.status, 422);
    assert_eq!(again.code(), "NO_HINT");
    assert_eq!(again.json()["errors"][0]["field"], "ops[0].part");
    let none = fx.patch(json!([dismiss_op(1)])).await;
    assert_eq!((none.status, none.code().as_str()), (422, "NO_HINT"));

    let undone = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    assert_eq!(undone.status, 200, "{}", undone.text());
    assert_eq!(hints(&undone.json()).len(), 1);
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM section_edit_log WHERE section_version_id = $1 AND kind = 'dismiss'",
    )
    .bind(fx.version)
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn f03_r08_a_hint_alone_does_not_block_complete() {
    let fx = fixture(Some("A")).await;
    assert_eq!(hints(&fx.read().await.json()).len(), 1);
    let blocking: Vec<Value> = fx.read().await.json()["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|warning| warning["code"] != "NO_READING_TIME")
        .cloned()
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
    let done = fx
        .api
        .complete_import(fx.owner, fx.import, false, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let state: String = sqlx::query_scalar(
        "SELECT t.state FROM tests t JOIN sections s ON s.test_id = t.id \
         JOIN section_versions v ON v.section_id = s.id WHERE v.id = $1",
    )
    .bind(fx.version)
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(state, "complete");
}
