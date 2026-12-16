//! The transcript of a section for `learning`.

#![cfg(test)]

use crate::support;

use content::domain::tree::{
    AudioEdit, AudioFile, EditKind, Evidence, SectionContent, Sentence, Transcript,
    TranscriptSource, Word,
};
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, listening_content};
use uuid::Uuid;

struct Fixture {
    api: Api,
    owner: Caller,
    section_id: Uuid,
    test_id: Uuid,
    files: Vec<(i32, i32, Uuid)>,
}

fn sentence(text: &str, marks: Option<(i32, i32)>) -> Sentence {
    Sentence {
        text: text.to_owned(),
        speaker: None,
        start_ms: marks.map(|(start, _)| start),
        end_ms: marks.map(|(_, end)| end),
        underlined: false,
        words: Vec::new(),
    }
}

fn word(text: &str, start: i32, end: i32, confidence: f32) -> Word {
    Word {
        text: text.to_owned(),
        start_ms: start,
        end_ms: end,
        confidence: Some(confidence),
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

fn evidence(seqs: Vec<i32>) -> Evidence {
    Evidence {
        text: "evidence".to_owned(),
        start_ms: None,
        end_ms: None,
        align_score: None,
        page_number: None,
        bbox: None,
        sentence_seqs: seqs,
    }
}

/// Part 1: 100 s of audio with a cut that keeps 5 s to 100 s, a book transcript of four
/// sentences (one cut away, one with no marks). Part 2: all three sources. Part 3: book and
/// stt, and a second audio file. Part 4: stt only.
fn tree(files: &[(i32, i32, Uuid)]) -> SectionContent {
    let audio: Vec<(i32, Uuid)> = files
        .iter()
        .filter(|(_, position, _)| *position == 1)
        .map(|(part, _, id)| (*part, *id))
        .collect();
    let mut content = listening_content(&TreeSpec::default(), &audio);
    content.audio[0].duration_ms = Some(100_000);
    for (part, position, id) in files.iter().filter(|(_, position, _)| *position == 2) {
        content.audio.push(AudioFile {
            part: *part,
            position: *position,
            file_id: *id,
            duration_ms: Some(60_000),
        });
    }
    content.audio_edits = vec![AudioEdit {
        part: 1,
        seq: 1,
        kind: EditKind::Cut,
        start_ms: Some(5_000),
        end_ms: Some(100_000),
        at_ms: None,
        duration_ms: None,
        undone: false,
    }];
    let mut with_words = sentence("The library opens.", Some((10_000, 14_000)));
    with_words.words = vec![
        word("The", 10_000, 11_000, 0.59),
        word("library", 11_000, 12_500, 0.60),
        word("opens", 12_500, 14_000, 0.95),
    ];
    content.transcripts = vec![
        transcript(
            1,
            TranscriptSource::Book,
            vec![
                sentence("Cut away.", Some((1_000, 3_000))),
                sentence("No marks.", None),
                with_words,
                sentence("Later.", Some((20_000, 22_000))),
            ],
        ),
        transcript(
            2,
            TranscriptSource::Stt,
            vec![sentence("from stt", Some((1_000, 2_000)))],
        ),
        transcript(
            2,
            TranscriptSource::Book,
            vec![sentence("from book", Some((1_000, 2_000)))],
        ),
        transcript(
            2,
            TranscriptSource::User,
            vec![sentence("from user", Some((1_000, 2_000)))],
        ),
        transcript(
            3,
            TranscriptSource::Stt,
            vec![sentence("p3 stt", Some((1_000, 2_000)))],
        ),
        transcript(
            3,
            TranscriptSource::Book,
            vec![sentence("p3 book", Some((1_000, 2_000)))],
        ),
        transcript(
            4,
            TranscriptSource::Stt,
            vec![sentence("p4 stt", Some((1_000, 2_000)))],
        ),
    ];
    for group in &mut content.groups {
        for question in &mut group.questions {
            question.evidence = match question.number {
                1 => Some(evidence(vec![3])),
                2 => Some(evidence(vec![3])),
                11 => Some(evidence(vec![1])),
                _ => None,
            };
        }
    }
    content
}

async fn fixture_with(edit: impl FnOnce(&mut SectionContent)) -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let mut files = Vec::new();
    for part in 1..=4 {
        files.push((
            part,
            1,
            api.db.insert_audio_file(owner.user_id, "part.wav").await,
        ));
    }
    files.push((
        3,
        2,
        api.db.insert_audio_file(owner.user_id, "part3b.wav").await,
    ));
    let mut content = tree(&files);
    edit(&mut content);
    let spec = TreeSpec::default();
    let audio: Vec<(i32, Uuid)> = files.iter().map(|(part, _, id)| (*part, *id)).collect();
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Transcript", &spec),
            &content,
            audio,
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
        test_id: seeded.test_id,
        files,
    }
}

async fn fixture() -> Fixture {
    fixture_with(|_| {}).await
}

async fn ask(fx: &Fixture, user: Uuid, audio: Option<bool>) -> Reply {
    let mut path = format!(
        "/internal/v1/sections/{}/transcript?user_id={user}",
        fx.section_id
    );
    if let Some(audio) = audio {
        path.push_str(&format!("&audio={audio}"));
    }
    fx.api.send(fx.api.as_service(get(&path), "learning")).await
}

fn of_part(body: &Value, part: i64) -> Vec<&Value> {
    body["sentences"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|sentence| sentence["part"] == part)
        .collect()
}

#[tokio::test]
async fn f03_r02_user_b_cannot_read_user_a_section_transcript() {
    let fx = fixture().await;
    let stranger = Uuid::now_v7();
    let denied = ask(&fx, stranger, Some(false)).await;
    assert_eq!(denied.status, 404);
    assert_eq!(denied.code(), "NOT_FOUND");
    let unknown = fx
        .api
        .send(fx.api.as_service(
            get(&format!(
                "/internal/v1/sections/{}/transcript?user_id={}",
                Uuid::now_v7(),
                fx.owner.user_id
            )),
            "learning",
        ))
        .await;
    assert_eq!(unknown.without_trace(), denied.without_trace());

    let own = ask(&fx, fx.owner.user_id, None).await;
    assert_eq!(own.status, 200, "{}", own.text());
    assert_eq!(own.header("cache-control").as_deref(), Some("no-store"));
    let body = own.json();
    assert_eq!(body["section_id"], json!(fx.section_id));

    sqlx::query("UPDATE tests SET withdrawn_at = now() WHERE id = $1")
        .bind(fx.test_id)
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    let withdrawn = ask(&fx, fx.owner.user_id, None).await;
    assert_eq!(withdrawn.status, 410);
    assert_eq!(withdrawn.code(), "WITHDRAWN");

    sqlx::query("UPDATE tests SET withdrawn_at = NULL, deleted_at = now() WHERE id = $1")
        .bind(fx.test_id)
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    assert_eq!(ask(&fx, fx.owner.user_id, None).await.status, 404);
}

#[tokio::test]
async fn f03_r02_content_transcript_needs_a_service_token_and_a_valid_query() {
    let fx = fixture().await;
    let path = format!(
        "/internal/v1/sections/{}/transcript?user_id={}",
        fx.section_id, fx.owner.user_id
    );
    assert_eq!(fx.api.send(get(&path)).await.status, 401);
    assert_eq!(
        fx.api
            .send(fx.api.as_user(get(&path), fx.owner))
            .await
            .status,
        401
    );
    let no_user = format!("/internal/v1/sections/{}/transcript", fx.section_id);
    let reply = fx
        .api
        .send(fx.api.as_service(get(&no_user), "learning"))
        .await;
    assert_eq!(reply.status, 422);
    let bad_audio = format!("{path}&audio=maybe");
    let reply = fx
        .api
        .send(fx.api.as_service(get(&bad_audio), "learning"))
        .await;
    assert_eq!(reply.status, 422);
}

#[tokio::test]
async fn f03_r02_content_transcript_marks_are_on_the_play_timeline() {
    let fx = fixture().await;
    let body = ask(&fx, fx.owner.user_id, Some(false)).await.json();
    let part1 = of_part(&body, 1);
    // "Cut away." is cut out of the audio and "No marks." has no marks: neither is given.
    assert_eq!(part1.len(), 2, "{part1:?}");
    assert_eq!(part1[0]["text"], "The library opens.");
    assert_eq!(part1[0]["index"], 0);
    assert_eq!(part1[0]["start_ms"], 5_000);
    assert_eq!(part1[0]["end_ms"], 9_000);
    assert_eq!(part1[0]["speaker"], Value::Null);
    assert_eq!(part1[1]["text"], "Later.");
    assert_eq!(part1[1]["index"], 1);
    assert_eq!(part1[1]["start_ms"], 15_000);
    assert_eq!(part1[1]["end_ms"], 17_000);
    let words = part1[0]["words"].as_array().unwrap();
    assert_eq!(
        (words[0]["start_ms"].as_i64(), words[0]["end_ms"].as_i64()),
        (Some(5_000), Some(6_000))
    );
    assert_eq!(of_part(&body, 2)[0]["index"], 0);
    assert_ne!(part1[0]["id"], part1[1]["id"]);
    let again = ask(&fx, fx.owner.user_id, Some(false)).await.json();
    assert_eq!(of_part(&again, 1)[0]["id"], part1[0]["id"]);
}

#[tokio::test]
async fn f03_r05_transcript_source_order_and_question_numbers() {
    let fx = fixture().await;
    let body = ask(&fx, fx.owner.user_id, Some(false)).await.json();
    assert_eq!(of_part(&body, 2)[0]["text"], "from user");
    assert_eq!(of_part(&body, 3)[0]["text"], "p3 book");
    assert_eq!(of_part(&body, 4)[0]["text"], "p4 stt");
    // Questions 1 and 2 name the third sentence of part 1 (the first one that is given).
    assert_eq!(of_part(&body, 1)[0]["question_numbers"], json!([1, 2]));
    assert_eq!(of_part(&body, 1)[1]["question_numbers"], json!([]));
    assert_eq!(of_part(&body, 2)[0]["question_numbers"], json!([11]));
    let flags: Vec<bool> = of_part(&body, 1)[0]["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word["low_confidence"].as_bool().unwrap())
        .collect();
    assert_eq!(flags, [true, false, false]);
}

#[tokio::test]
async fn f03_r05_a_section_without_marks_has_no_transcript() {
    let fx = fixture_with(|content| {
        for transcript in &mut content.transcripts {
            for sentence in &mut transcript.sentences {
                sentence.start_ms = None;
                sentence.end_ms = None;
                sentence.words.clear();
            }
        }
    })
    .await;
    let reply = ask(&fx, fx.owner.user_id, Some(false)).await;
    assert_eq!(reply.status, 404);
    assert_eq!(reply.code(), "NO_TRANSCRIPT");
}

#[tokio::test]
async fn f03_r02_audio_links_only_with_audio_true() {
    let fx = fixture().await;
    let memory = fx.api.memory.clone().unwrap();
    let off = ask(&fx, fx.owner.user_id, Some(false)).await.json();
    assert_eq!(off["audio"], json!([]));
    assert!(memory.linked_keys().is_empty());

    let on = ask(&fx, fx.owner.user_id, Some(true)).await.json();
    let audio = on["audio"].as_array().unwrap();
    assert_eq!(audio.len(), 4);
    let parts: Vec<i64> = audio.iter().map(|a| a["part"].as_i64().unwrap()).collect();
    assert_eq!(parts, [1, 2, 3, 4]);
    // The cut keeps 95 s of part 1; part 3 has two files and the link is for the first.
    assert_eq!(audio[0]["duration_ms"], 95_000);
    assert_eq!(audio[2]["duration_ms"], 120_000);
    let expected: Vec<String> = fx
        .files
        .iter()
        .filter(|(_, position, _)| *position == 1)
        .map(|(_, _, id)| format!("uploads/{}/{id}", fx.owner.user_id))
        .collect();
    assert_eq!(memory.linked_keys(), expected);
    let expires = audio[0]["expires_at"].as_str().unwrap();
    let expires =
        time::OffsetDateTime::parse(expires, &time::format_description::well_known::Rfc3339)
            .unwrap();
    assert_eq!(expires - fx.api.now(), time::Duration::hours(4));
    // The default is with links.
    let default = ask(&fx, fx.owner.user_id, None).await.json();
    assert_eq!(default["audio"].as_array().unwrap().len(), 4);
}
