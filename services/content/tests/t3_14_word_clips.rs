//! Finding a word in the learner's own audio, for `learning`
//! (`GET /internal/v1/transcripts/search`).

#![cfg(test)]

use crate::support;

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use content::domain::tree::{
    AudioEdit, AudioFile, EditKind, Embed, SectionContent, Sentence, Skill, Transcript,
    TranscriptSource,
};
use content::domain::word_search::Search;
use content::seed_cli::{EXIT_DONE, run_with_store};
use content::store::objects::ObjectStore;
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, listening_content};
use uuid::Uuid;

const PATH: &str = "/internal/v1/transcripts/search";

fn sentence(text: &str, start: i32, end: i32) -> Sentence {
    Sentence {
        text: text.to_owned(),
        speaker: None,
        start_ms: Some(start),
        end_ms: Some(end),
        underlined: false,
        words: Vec::new(),
    }
}

fn transcript(part: i32, source: TranscriptSource, sentences: Vec<Sentence>) -> Transcript {
    Transcript {
        part,
        source,
        revision: 1,
        sentences,
    }
}

/// A part 1 book transcript with one sentence per text, five seconds apart.
fn lines(texts: &[&str]) -> Transcript {
    let sentences = texts
        .iter()
        .zip(0..)
        .map(|(text, index)| sentence(text, index * 5_000, index * 5_000 + 4_000))
        .collect();
    transcript(1, TranscriptSource::Book, sentences)
}

/// A test of one Listening section with one 60 s file per part, not yet completed.
struct Draft {
    test_id: Uuid,
    version_id: Uuid,
    section_id: Uuid,
    files: Vec<Uuid>,
}

async fn draft(
    api: &Api,
    owner: Uuid,
    title: &str,
    edit: impl FnOnce(&mut SectionContent),
) -> Draft {
    let spec = TreeSpec::default();
    let mut audio = Vec::new();
    for part in 1..=4 {
        audio.push((part, api.db.insert_audio_file(owner, "part.wav").await));
    }
    let mut content = listening_content(&spec, &audio);
    edit(&mut content);
    let seeded = api
        .seed_content(owner, &SeedTest::new(title, &spec), &content, audio)
        .await;
    let section_id = api.section_of(seeded.test_id).await;
    Draft {
        test_id: seeded.test_id,
        version_id: seeded.version_id,
        section_id,
        files: seeded.audio,
    }
}

async fn finish(api: &Api, owner: Uuid, test_id: Uuid, version_id: Uuid) {
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner, version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
}

async fn complete(
    api: &Api,
    owner: Uuid,
    title: &str,
    edit: impl FnOnce(&mut SectionContent),
) -> Draft {
    let made = draft(api, owner, title, edit).await;
    finish(api, owner, made.test_id, made.version_id).await;
    made
}

async fn with_lines(api: &Api, owner: Uuid, title: &str, texts: &[&str]) -> Draft {
    complete(api, owner, title, |content| {
        content.transcripts = vec![lines(texts)];
    })
    .await
}

async fn ask(api: &Api, query: &str) -> Reply {
    api.send(api.as_service(get(&format!("{PATH}?{query}")), "learning"))
        .await
}

async fn items(api: &Api, user: Uuid, word: &str) -> Vec<Value> {
    let reply = ask(api, &format!("user_id={user}&word={word}&limit=50")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    reply.json()["items"].as_array().unwrap().clone()
}

fn texts(items: &[Value]) -> BTreeSet<String> {
    items
        .iter()
        .map(|item| item["text"].as_str().unwrap().to_owned())
        .collect()
}

fn sections(items: &[Value]) -> BTreeSet<String> {
    items
        .iter()
        .map(|item| item["section_id"].as_str().unwrap().to_owned())
        .collect()
}

fn set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[tokio::test]
async fn f07_r05_a_search_returns_only_the_callers_audio() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let mine = with_lines(
        &api,
        a.user_id,
        "Museum visit",
        &["The curator opened the gallery.", "Nothing here."],
    )
    .await;
    with_lines(&api, b.user_id, "Theirs", &["A curator and a lighthouse."]).await;

    let found = items(&api, a.user_id, "curator").await;
    assert_eq!(sections(&found), set(&[&mine.section_id.to_string()]));
    assert_eq!(found.len(), 1);
    let item = &found[0];
    assert_eq!(item["test_id"], json!(mine.test_id));
    assert_eq!(item["test_title"], "Museum visit");
    assert_eq!(item["version_id"], json!(mine.version_id));
    assert_eq!(item["part"], 1);
    assert_eq!(item["text"], "The curator opened the gallery.");
    assert_eq!(item["accent"], Value::Null);
    assert_eq!(
        (item["start_ms"].as_i64(), item["end_ms"].as_i64()),
        (Some(0), Some(4_000))
    );
    assert!(
        item["audio"]["url"]
            .as_str()
            .unwrap()
            .ends_with(&mine.files[0].to_string()),
        "{item}"
    );
    assert!(item["audio"]["expires_at"].is_string());

    // The id is the one the transcript call gives the same sentence.
    let other = api
        .send(api.as_service(
            get(&format!(
                "/internal/v1/sections/{}/transcript?user_id={}&audio=false",
                mine.section_id, a.user_id
            )),
            "learning",
        ))
        .await;
    assert_eq!(other.json()["sentences"][0]["id"], item["sentence_id"]);

    assert_eq!(
        items(&api, a.user_id, "lighthouse").await,
        Vec::<Value>::new()
    );
    assert_eq!(
        items(&api, Uuid::now_v7(), "curator").await,
        Vec::<Value>::new()
    );
}

#[tokio::test]
async fn f07_r05_trashed_withdrawn_and_draft_only_tests_are_not_searched() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let trashed = with_lines(&api, owner.user_id, "Trashed", &["A harbour."]).await;
    let withdrawn = with_lines(&api, owner.user_id, "Withdrawn", &["A harbour."]).await;
    draft(&api, owner.user_id, "Draft", |content| {
        content.transcripts = vec![lines(&["A harbour."])];
    })
    .await;
    for (sql, id) in [
        (
            "UPDATE tests SET deleted_at = now() WHERE id = $1",
            trashed.test_id,
        ),
        (
            "UPDATE tests SET withdrawn_at = now() WHERE id = $1",
            withdrawn.test_id,
        ),
    ] {
        sqlx::query(sql)
            .bind(id)
            .execute(&api.db.pool)
            .await
            .unwrap();
    }
    assert_eq!(
        items(&api, owner.user_id, "harbour").await,
        Vec::<Value>::new()
    );
}

#[tokio::test]
async fn f07_r05_only_the_newest_complete_version_is_searched() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let made = with_lines(&api, owner.user_id, "Versions", &["An old lantern."]).await;
    let spec = TreeSpec::default();
    let audio: Vec<(i32, Uuid)> = (1..).zip(made.files.iter().copied()).collect();
    let mut content = listening_content(&spec, &audio);
    content.transcripts = vec![lines(&["A new compass."])];
    let second = api
        .seed_section(
            owner.user_id,
            made.test_id,
            Skill::Listening,
            None,
            &content,
        )
        .await;

    // A newer draft does not hide the complete version.
    assert_eq!(items(&api, owner.user_id, "lantern").await.len(), 1);
    assert_eq!(
        items(&api, owner.user_id, "compass").await,
        Vec::<Value>::new()
    );

    finish(&api, owner.user_id, made.test_id, second).await;
    assert_eq!(
        items(&api, owner.user_id, "lantern").await,
        Vec::<Value>::new()
    );
    let found = items(&api, owner.user_id, "compass").await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["version_id"], json!(second));
}

#[tokio::test]
async fn f07_r05_a_corrected_transcript_wins() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    complete(&api, owner.user_id, "Corrected", |content| {
        content.transcripts = vec![
            transcript(
                1,
                TranscriptSource::Stt,
                vec![sentence("The colonel arrived.", 1_000, 2_000)],
            ),
            transcript(
                1,
                TranscriptSource::User,
                vec![sentence("The kernel arrived.", 1_000, 2_000)],
            ),
        ];
    })
    .await;
    assert_eq!(
        items(&api, owner.user_id, "colonel").await,
        Vec::<Value>::new()
    );
    assert_eq!(
        texts(&items(&api, owner.user_id, "kernel").await),
        set(&["The kernel arrived."])
    );
}

#[tokio::test]
async fn f07_r05_marks_are_inside_the_right_audio_file() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let second = api.db.insert_audio_file(owner.user_id, "part1b.wav").await;
    let made = complete(&api, owner.user_id, "Two files", |content| {
        content.audio.push(AudioFile {
            part: 1,
            position: 2,
            file_id: second,
            duration_ms: Some(120_000),
        });
        content.transcripts = vec![transcript(
            1,
            TranscriptSource::Book,
            vec![
                sentence("A meadow crossing the end.", 118_000, 125_000),
                sentence("A meadow in the second file.", 70_000, 73_000),
                sentence("A meadow past the last file.", 130_000, 131_000),
            ],
        )];
    })
    .await;
    // Marks past the audio cannot be saved, so the second file is shortened afterwards.
    sqlx::query("UPDATE section_audio SET duration_ms = 60000 WHERE file_id = $1")
        .bind(second)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let found = items(&api, owner.user_id, "meadow").await;
    let marks: HashMap<&str, (i64, i64, &str)> = found
        .iter()
        .map(|item| {
            (
                item["text"].as_str().unwrap(),
                (
                    item["start_ms"].as_i64().unwrap(),
                    item["end_ms"].as_i64().unwrap(),
                    item["audio"]["url"].as_str().unwrap(),
                ),
            )
        })
        .collect();
    assert_eq!(marks.len(), 2, "{found:?}");
    for (text, expected) in [
        ("A meadow in the second file.", (10_000, 13_000)),
        ("A meadow crossing the end.", (58_000, 60_000)),
    ] {
        let (start, end, url) = marks[text];
        assert_eq!((start, end), expected, "{text}");
        assert!(url.ends_with(&second.to_string()), "{url}");
    }
    assert!(!made.files.contains(&second));
}

#[tokio::test]
async fn f07_r05_cut_sentences_and_video_parts_are_left_out() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    complete(&api, owner.user_id, "Cut and video", |content| {
        content.audio.retain(|file| file.part != 2);
        content.embeds = vec![Embed {
            part: 2,
            provider: "youtube".to_owned(),
            video_id: "dQw4w9WgXcQ".to_owned(),
        }];
        content.audio_edits = vec![AudioEdit {
            part: 1,
            seq: 1,
            kind: EditKind::Cut,
            start_ms: Some(5_000),
            end_ms: Some(60_000),
            at_ms: None,
            duration_ms: None,
            undone: false,
        }];
        content.transcripts = vec![
            transcript(
                1,
                TranscriptSource::Book,
                vec![
                    sentence("An orchard cut away.", 1_000, 3_000),
                    sentence("An orchard kept.", 10_000, 12_000),
                ],
            ),
            transcript(
                2,
                TranscriptSource::User,
                vec![sentence("An orchard on video.", 1_000, 3_000)],
            ),
        ];
    })
    .await;
    let found = items(&api, owner.user_id, "orchard").await;
    assert_eq!(texts(&found), set(&["An orchard kept."]));
    // Marks are inside the file, not on the play timeline that starts at the cut.
    assert_eq!(found[0]["start_ms"], 10_000);
}

#[tokio::test]
async fn f07_r05_a_file_that_is_gone_is_skipped() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let made = complete(&api, owner.user_id, "Gone", |content| {
        content.transcripts = vec![
            lines(&["A glacier in part one."]),
            transcript(
                2,
                TranscriptSource::Book,
                vec![sentence("A glacier in part two.", 1_000, 2_000)],
            ),
        ];
    })
    .await;
    sqlx::query("UPDATE files SET deleted_at = now() WHERE id = $1")
        .bind(made.files[0])
        .execute(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(
        texts(&items(&api, owner.user_id, "glacier").await),
        set(&["A glacier in part two."])
    );
}

#[tokio::test]
async fn f07_r05_sections_without_the_whole_word_take_no_place() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    for number in 0..40 {
        with_lines(
            &api,
            owner.user_id,
            &format!("Noise {number}"),
            &[
                "Now we start the last part in the hall.",
                "The front of a state-of-the-art room.",
            ],
        )
        .await;
    }
    with_lines(
        &api,
        owner.user_id,
        "Gallery",
        &["Modern art is in front of you."],
    )
    .await;
    for word in ["art", "in+front+of"] {
        for _ in 0..10 {
            assert_eq!(
                texts(&items(&api, owner.user_id, word).await),
                set(&["Modern art is in front of you."]),
                "{word}"
            );
        }
    }
}

/// The database chooses the sections and the matcher the sentences: both must read a word the
/// same way, or a section without it takes a place, or one with it is never looked at.
#[tokio::test]
async fn f07_r05_the_database_filter_reads_words_like_the_matcher() {
    let api = Api::with_memory().await;
    let sentences = [
        "Modern ART, mostly.",
        "Start the artist.",
        "A state-of-the-art room.",
        "The modern-art room.",
        "'Art' - they said.",
        "The art's-",
        "-art",
        "It's an art'x.",
        "The curator\u{2019}s car.",
        "The curators' cars.",
        "A curator 's car.",
        "Ask the curator\u{2019}s assistant.",
        "Two car parks.",
        "The car-park is full.",
        "A car - park.",
        "A car, park it.",
        "Leave the car in the park.",
        "A car 's park.",
        "Right in  front\nof you.",
        "Right in front-of you.",
        "\u{2018}Studies\u{2019} show it.",
        "A well-known man.",
        "At ten o\u{2019}clock.",
        "Two Caf\u{e9}s.",
    ];
    for word in [
        "art",
        "curator",
        "curator car",
        "car park",
        "in front of",
        "study",
        "well-known",
        "o'clock",
        "caf\u{e9}",
    ] {
        let search = Search::parse(word).unwrap();
        for sentence in sentences {
            let passes: bool = sqlx::query_scalar("SELECT translate(lower($1), '’‘', '''''') ~ $2")
                .bind(sentence)
                .bind(search.sql_pattern())
                .fetch_one(&api.db.pool)
                .await
                .unwrap();
            assert_eq!(passes, search.matches(sentence), "{word}: {sentence}");
        }
    }
}

#[tokio::test]
async fn f07_r05_a_partly_cut_sentence_plays_only_the_kept_audio() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let second = api.db.insert_audio_file(owner.user_id, "part1b.wav").await;
    let made = complete(&api, owner.user_id, "Partly cut", |content| {
        content.audio.push(AudioFile {
            part: 1,
            position: 2,
            file_id: second,
            duration_ms: Some(60_000),
        });
        // The cut starts where the second file starts.
        content.audio_edits = vec![AudioEdit {
            part: 1,
            seq: 1,
            kind: EditKind::Cut,
            start_ms: Some(60_000),
            end_ms: Some(100_000),
            at_ms: None,
            duration_ms: None,
            undone: false,
        }];
        content.transcripts = vec![transcript(
            1,
            TranscriptSource::Book,
            vec![
                sentence("A tunnel before the cut.", 59_000, 62_000),
                sentence("A tunnel after the cut.", 98_000, 104_000),
            ],
        )];
    })
    .await;
    let found = items(&api, owner.user_id, "tunnel").await;
    let marks: BTreeSet<(i64, i64)> = found
        .iter()
        .map(|item| {
            let url = item["audio"]["url"].as_str().unwrap();
            assert!(url.ends_with(&second.to_string()), "{item}");
            (
                item["start_ms"].as_i64().unwrap(),
                item["end_ms"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(marks, BTreeSet::from([(0, 2_000), (38_000, 40_000)]));
    assert!(!made.files.contains(&second));
}

#[tokio::test]
async fn f07_r05_accent_prefers_the_owners_label() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let made = with_lines(&api, owner.user_id, "Accent", &["A violin."]).await;
    assert_eq!(
        items(&api, owner.user_id, "violin").await[0]["accent"],
        Value::Null
    );
    api.put_label(made.test_id, "accent", 1, 0, "ai", "british")
        .await;
    assert_eq!(
        items(&api, owner.user_id, "violin").await[0]["accent"],
        "british"
    );
    api.put_label(made.test_id, "accent", 1, 0, "user", "australian")
        .await;
    assert_eq!(
        items(&api, owner.user_id, "violin").await[0]["accent"],
        "australian"
    );
}

#[tokio::test]
async fn f07_r05_results_are_limited_and_spread() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let many: Vec<String> = (1..=6).map(|n| format!("Falcon number {n}.")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut all = BTreeSet::new();
    for title in ["One", "Two", "Three"] {
        all.insert(
            with_lines(&api, owner.user_id, title, &many)
                .await
                .section_id
                .to_string(),
        );
    }
    let reply = ask(
        &api,
        &format!("user_id={}&word=falcon&limit=7", owner.user_id),
    )
    .await;
    let found = reply.json()["items"].as_array().unwrap().clone();
    assert_eq!(found.len(), 7, "{}", reply.text());
    assert_eq!(sections(&found), all);
    for section in &all {
        let count = found
            .iter()
            .filter(|item| item["section_id"] == json!(section))
            .count();
        assert!(count <= 3, "{count}");
    }
    let ids: BTreeSet<&str> = found
        .iter()
        .map(|item| item["sentence_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 7);
    assert_eq!(items(&api, owner.user_id, "falcon").await.len(), 9);
}

#[tokio::test]
async fn f07_r05_wildcards_in_the_word_are_plain_text() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    with_lines(
        &api,
        owner.user_id,
        "Wildcards",
        &["A cab arrived.", "An axxb test.", "Look at a b now."],
    )
    .await;
    for word in ["a%25b", "a_b"] {
        assert_eq!(
            texts(&items(&api, owner.user_id, word).await),
            set(&["Look at a b now."]),
            "{word}"
        );
    }
    for word in ["%25", "_", "%5C"] {
        let reply = ask(&api, &format!("user_id={}&word={word}", owner.user_id)).await;
        assert_eq!(reply.status, 422, "{word}: {}", reply.text());
    }
}

#[tokio::test]
async fn f07_r05_bad_queries_are_422_and_people_are_refused() {
    let api = Api::with_memory().await;
    let user = Uuid::now_v7();
    let long = "a".repeat(61);
    for (query, field, code) in [
        ("word=tea".to_owned(), "user_id", "REQUIRED"),
        ("user_id=nope&word=tea".to_owned(), "user_id", "INVALID"),
        (format!("user_id={user}"), "word", "REQUIRED"),
        (
            format!("user_id={user}&word=tea&word=cup"),
            "word",
            "INVALID",
        ),
        (format!("user_id={user}&word={long}"), "word", "INVALID"),
        (
            format!("user_id={user}&word=a+b+c+d+e+f"),
            "word",
            "INVALID",
        ),
        (format!("user_id={user}&word=+++"), "word", "INVALID"),
        (
            format!("user_id={user}&word=tea&limit=0"),
            "limit",
            "INVALID",
        ),
        (
            format!("user_id={user}&word=tea&limit=51"),
            "limit",
            "INVALID",
        ),
        (
            format!("user_id={user}&word=tea&limit=x"),
            "limit",
            "INVALID",
        ),
        (
            format!("user_id={user}&user_id={user}&word=tea"),
            "user_id",
            "INVALID",
        ),
    ] {
        let reply = ask(&api, &query).await;
        assert_eq!(reply.status, 422, "{query}: {}", reply.text());
        let errors = reply.json()["errors"].clone();
        assert_eq!(errors[0]["field"], field, "{query}: {errors}");
        assert_eq!(errors[0]["code"], code, "{query}: {errors}");
    }
    let path = format!("{PATH}?user_id={user}&word=tea");
    let person = api.send(api.as_user(get(&path), Caller::new())).await;
    assert_eq!(person.status, 401);
    let anonymous = api.send(get(&path)).await;
    assert_eq!(anonymous.status, 401);
}

/// Four tiny WAV files (two seconds each) in a folder of their own.
struct AudioDir(PathBuf);

impl AudioDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("content-clips-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        for part in 1..=4_u8 {
            let mut bytes = vec![0_u8; 44];
            bytes[0..4].copy_from_slice(b"RIFF");
            bytes[8..12].copy_from_slice(b"WAVE");
            bytes[28..32].copy_from_slice(&32_000_u32.to_le_bytes());
            bytes[40..44].copy_from_slice(&64_000_u32.to_le_bytes());
            bytes.extend(std::iter::repeat_n(part, 64_000));
            std::fs::write(dir.join(format!("t1_audio{part}.wav")), bytes).unwrap();
        }
        Self(dir)
    }
}

impl Drop for AudioDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn f07_r05_the_seeded_sample_test_is_searchable() {
    let api = Api::with_memory().await;
    let user = Caller::new();
    let audio = AudioDir::new();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ielts-ai-test-1");
    let args = [
        "--user-id".to_owned(),
        user.user_id.to_string(),
        "--fixture-dir".to_owned(),
        fixture.to_string_lossy().into_owned(),
        "--audio-dir".to_owned(),
        audio.0.to_string_lossy().into_owned(),
    ];
    let env: HashMap<&str, String> = HashMap::from([
        ("DATABASE_URL", api.db.url()),
        ("S3_ENDPOINT", "http://127.0.0.1:9090".to_owned()),
        ("S3_BUCKET", "uploads".to_owned()),
    ]);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let store: Arc<dyn ObjectStore> = api.state.objects.clone();
    let code = run_with_store(
        &args,
        &|name: &str| env.get(name).cloned(),
        store,
        &mut out,
        &mut err,
    )
    .await;
    assert_eq!(code, EXIT_DONE, "{}", String::from_utf8_lossy(&err));

    let found = items(&api, user.user_id, "fennimore").await;
    assert!(!found.is_empty());
    for item in &found {
        let (start, end) = (
            item["start_ms"].as_i64().unwrap(),
            item["end_ms"].as_i64().unwrap(),
        );
        assert!(0 <= start && start < end && end <= 2_000, "{item}");
    }
}
