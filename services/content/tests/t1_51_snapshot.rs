#![cfg(test)]

use crate::support;

use std::collections::BTreeSet;

use content::domain::tree::{
    AnswerGroup, AnswerOrder, AudioEdit, EditKind, Evidence, SectionContent, Sentence, Transcript,
    TranscriptSource, Word, WordLimit,
};
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, listening_content, post, sha};
use uuid::Uuid;

const FORBIDDEN: [&str; 15] = [
    "accepted",
    "accepted_set",
    "answer",
    "answers",
    "evidence",
    "transcript",
    "transcripts",
    "sentences",
    "words",
    "explanation",
    "flags",
    "ai",
    "key",
    "body",
    "rules",
];

fn keys_of(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (name, inner) in map {
                found.insert(name.clone());
                // `word_limit` is the question's own limit {words, numbers}, not recognised words.
                if name != "word_limit" {
                    keys_of(inner, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys_of(item, found)),
        _ => {}
    }
}

async fn snapshot(api: &Api, section: Uuid, user: Uuid) -> Reply {
    api.send(
        api.as_service(
            post("/internal/v1/snapshots")
                .fresh_key()
                .json(&json!({"section_id": section, "user_id": user})),
            "practice",
        ),
    )
    .await
}

async fn section_of(api: &Api, test: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(test)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

/// A finished test with audio (one file a part, 60 s), a cut and a 3 s silence in part 1, an
/// answer group on questions 39 and 40, and every kind of data that must never leave.
fn rich_content(spec: &TreeSpec, audio: &[(i32, Uuid)]) -> SectionContent {
    let mut content = listening_content(spec, audio);
    content.audio_edits = vec![
        AudioEdit {
            part: 1,
            seq: 1,
            kind: EditKind::Cut,
            start_ms: Some(1_000),
            end_ms: Some(51_000),
            at_ms: None,
            duration_ms: None,
            undone: false,
        },
        AudioEdit {
            part: 1,
            seq: 2,
            kind: EditKind::Silence,
            start_ms: None,
            end_ms: None,
            at_ms: Some(20_000),
            duration_ms: Some(3_000),
            undone: false,
        },
        AudioEdit {
            part: 2,
            seq: 3,
            kind: EditKind::Silence,
            start_ms: None,
            end_ms: None,
            at_ms: Some(5_000),
            duration_ms: Some(9_000),
            undone: true,
        },
    ];
    content.answer_groups = vec![AnswerGroup {
        questions: vec![39, 40],
        accepted_set: vec!["SECRETSET1".to_owned(), "SECRETSET2".to_owned()],
        order: AnswerOrder::Any,
    }];
    content.transcripts = vec![Transcript {
        part: 1,
        source: TranscriptSource::Book,
        revision: 1,
        sentences: vec![Sentence {
            text: "SECRETTRANSCRIPT".to_owned(),
            speaker: Some("SECRETSPEAKER".to_owned()),
            start_ms: Some(0),
            end_ms: Some(1000),
            underlined: false,
            words: vec![Word {
                text: "SECRETWORD".to_owned(),
                start_ms: 0,
                end_ms: 500,
                confidence: None,
            }],
        }],
    }];
    for group in &mut content.groups {
        for question in &mut group.questions {
            question.evidence = Some(Evidence {
                text: "SECRETEVIDENCE".to_owned(),
                start_ms: Some(1),
                end_ms: Some(2),
                align_score: None,
                page_number: None,
                bbox: None,
                sentence_seqs: vec![],
            });
            question.body = json!({
                "options": [
                    {"letter": "A", "text": "Printed A", "answer": "SECRETOPTION"},
                    "SECRETSTRING",
                ],
                "answer": "SECRETBODYANSWER",
                "note": "SECRETNOTE",
                "evidence": "SECRETBODYEVIDENCE",
            });
            if question.number == 5 {
                question.word_limit = Some(WordLimit {
                    words: 2,
                    numbers: 1,
                });
            }
            if question.number >= 39 {
                for answer in &mut question.answers {
                    answer.answer_group = Some(0);
                }
            }
        }
    }
    content
}

struct Finished {
    api: Api,
    owner: Caller,
    test_id: Uuid,
    section_id: Uuid,
    version_id: Uuid,
    files: Vec<Uuid>,
}

async fn finished(spec: &TreeSpec) -> Finished {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let mut audio = Vec::new();
    for part in &spec.audio_parts {
        audio.push((
            *part,
            api.db.insert_audio_file(owner.user_id, "part.wav").await,
        ));
    }
    for (index, (_, file)) in audio.iter().enumerate() {
        sqlx::query("UPDATE files SET sha256 = $2 WHERE id = $1")
            .bind(file)
            .bind(sha(u8::try_from(index).unwrap() + 1))
            .execute(&api.db.pool)
            .await
            .unwrap();
    }
    let content = rich_content(spec, &audio);
    let seed = SeedTest::new("Finished", spec);
    let seeded = api
        .seed_content(owner.user_id, &seed, &content, audio.clone())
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
    let section_id = section_of(&api, seeded.test_id).await;
    Finished {
        api,
        owner,
        test_id: seeded.test_id,
        section_id,
        version_id: seeded.version_id,
        files: audio.into_iter().map(|(_, id)| id).collect(),
    }
}

#[tokio::test]
async fn f01_r28_content_snapshot_is_of_the_complete_version_with_no_answers() {
    let spec = TreeSpec {
        both: vec![3],
        ..TreeSpec::default()
    };
    let fx = finished(&spec).await;
    let reply = snapshot(&fx.api, fx.section_id, fx.owner.user_id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["version_id"], json!(fx.version_id));
    assert_eq!(body["test_id"], json!(fx.test_id));
    assert_eq!(body["section_id"], json!(fx.section_id));
    assert_eq!(body["skill"], "listening");
    assert_eq!(body["parts"].as_array().unwrap().len(), 4);
    assert_eq!(body["questions"].as_array().unwrap().len(), 40);
    assert!(body.get("rules").is_none());
    // Audio: one entry a part, on the play timeline.
    let audio = body["audio"].as_array().unwrap();
    assert_eq!(audio.len(), 4);
    assert_eq!(audio[0]["part"], 1);
    assert_eq!(audio[0]["media_id"], json!(fx.files[0]));
    assert_eq!(audio[0]["sha256"], sha(1));
    assert_eq!(audio[0]["duration_ms"], 53_000);
    assert_eq!(
        audio[0]["segments"],
        json!([
            {"kind": "audio", "source_start_ms": 1000, "source_end_ms": 20000,
             "play_start_ms": 0, "duration_ms": 19000},
            {"kind": "silence", "play_start_ms": 19000, "duration_ms": 3000},
            {"kind": "audio", "source_start_ms": 20000, "source_end_ms": 51000,
             "play_start_ms": 22000, "duration_ms": 31000},
        ])
    );
    // A silence that was undone is not played.
    assert_eq!(audio[1]["duration_ms"], 60_000);
    assert_eq!(audio[1]["segments"].as_array().unwrap().len(), 1);
    // Questions and the group of the last two.
    let questions = body["questions"].as_array().unwrap();
    assert_eq!(questions[0]["number"], 1);
    assert_eq!(questions[0]["prompt"], "Question 1");
    assert_eq!(
        questions[4]["word_limit"],
        json!({"words": 2, "numbers": 1})
    );
    assert!(questions[0].get("group").is_none());
    assert_eq!(questions[38]["group"]["questions"], json!([39, 40]));
    assert_eq!(questions[38]["group"]["order"], "any");
    assert_eq!(questions[38]["group"]["id"], questions[39]["group"]["id"]);
    let ids: BTreeSet<&str> = questions
        .iter()
        .map(|q| q["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 40);
    let stored: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM questions WHERE section_version_id = $1")
            .bind(fx.version_id)
            .fetch_all(&fx.api.db.pool)
            .await
            .unwrap();
    for id in stored {
        assert!(ids.contains(id.to_string().as_str()));
    }
    // Nothing that must stay hidden.
    let text = reply.text();
    for secret in ["SECRET", "\"a3\"", "\"ai3\""] {
        assert!(!text.contains(secret), "{secret}");
    }
    let mut keys = BTreeSet::new();
    keys_of(&body, &mut keys);
    for name in FORBIDDEN {
        assert!(!keys.contains(name), "{name}");
    }
}

#[tokio::test]
async fn f01_r28_the_newest_complete_version_is_served_and_a_draft_is_not() {
    let spec = TreeSpec::default();
    let fx = finished(&spec).await;
    let first = snapshot(&fx.api, fx.section_id, fx.owner.user_id)
        .await
        .json();
    // A new draft of the same section (an edit after the test was finished) is not served.
    let audio: Vec<(i32, Uuid)> = (1..=4).zip(fx.files.iter().copied()).collect();
    let mut changed = listening_content(&spec, &audio);
    changed.groups[0].questions[0].prompt = "EDITED PROMPT".to_owned();
    fx.api
        .seed_section(
            fx.owner.user_id,
            fx.test_id,
            content::domain::tree::Skill::Listening,
            None,
            &changed,
        )
        .await;
    let again = snapshot(&fx.api, fx.section_id, fx.owner.user_id).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json()["version_id"], first["version_id"]);
    assert!(!again.text().contains("EDITED PROMPT"));
}

#[tokio::test]
async fn f03_r08_content_snapshot_access_and_refusals() {
    let spec = TreeSpec::default();
    let fx = finished(&spec).await;
    let stranger = Caller::new();
    // Another user's section, and one that does not exist: the same 404.
    let theirs = snapshot(&fx.api, fx.section_id, stranger.user_id).await;
    let nothing = snapshot(&fx.api, Uuid::now_v7(), fx.owner.user_id).await;
    assert_eq!(theirs.status, 404);
    assert_eq!(theirs.without_trace(), nothing.without_trace());
    // A user token is refused; so is no token.
    let as_user = fx
        .api
        .send(
            fx.api.as_user(
                post("/internal/v1/snapshots")
                    .fresh_key()
                    .json(&json!({"section_id": fx.section_id, "user_id": fx.owner.user_id})),
                fx.owner,
            ),
        )
        .await;
    assert_eq!(as_user.status, 401);
    let unsigned = fx
        .api
        .send(post("/internal/v1/snapshots").fresh_key().json(&json!({
            "section_id": fx.section_id, "user_id": fx.owner.user_id
        })))
        .await;
    assert_eq!(unsigned.status, 401);
    // A body without the user.
    let bad = fx
        .api
        .send(
            fx.api.as_service(
                post("/internal/v1/snapshots")
                    .fresh_key()
                    .json(&json!({"section_id": fx.section_id})),
                "practice",
            ),
        )
        .await;
    assert_eq!(bad.status, 422);
    // A section that was only a draft.
    let draft = fx
        .api
        .seed_draft(fx.owner.user_id, &SeedTest::new("Draft only", &spec))
        .await;
    let draft_section = section_of(&fx.api, draft.test_id).await;
    let reply = snapshot(&fx.api, draft_section, fx.owner.user_id).await;
    assert_eq!(reply.status, 404, "{}", reply.text());
    // A part without audio, then a question without an answer.
    for (spec, code) in [
        (
            TreeSpec {
                audio_parts: vec![1, 2, 4],
                ..TreeSpec::default()
            },
            "MISSING_AUDIO",
        ),
        (
            TreeSpec {
                unanswered: vec![7],
                ..TreeSpec::default()
            },
            "MISSING_ANSWERS",
        ),
        (
            TreeSpec {
                missing: vec![40],
                ..TreeSpec::default()
            },
            "MISSING_QUESTIONS",
        ),
    ] {
        let other = finished(&spec).await;
        let refused = snapshot(&other.api, other.section_id, other.owner.user_id).await;
        assert_eq!(refused.status, 422, "{code}: {}", refused.text());
        assert_eq!(refused.code(), "VALIDATION_FAILED");
        let found: Vec<String> = refused.json()["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                assert_eq!(e["field"], "section_id");
                e["code"].as_str().unwrap().to_owned()
            })
            .collect();
        assert!(found.contains(&code.to_owned()), "{found:?}");
    }
    // A withdrawn test.
    sqlx::query("UPDATE tests SET withdrawn_at = now() WHERE id = $1")
        .bind(fx.test_id)
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    let gone = snapshot(&fx.api, fx.section_id, fx.owner.user_id).await;
    assert_eq!(gone.status, 410);
    assert_eq!(gone.code(), "TEST_WITHDRAWN");
}

#[tokio::test]
async fn t1_51_get_test_gives_the_section_id() {
    let spec = TreeSpec::default();
    let fx = finished(&spec).await;
    let reading = fx
        .api
        .seed_section(
            fx.owner.user_id,
            fx.test_id,
            content::domain::tree::Skill::Reading,
            None,
            &listening_content(&spec, &[]),
        )
        .await;
    let mut tx = fx.api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, fx.api.db.ctx(), fx.owner.user_id, reading)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, skill FROM sections WHERE test_id = $1")
            .bind(fx.test_id)
            .fetch_all(&fx.api.db.pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    let path = format!("/api/v1/tests/{}", fx.test_id);
    let reply = fx.api.send(fx.api.as_user(get(&path), fx.owner)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let sections = reply.json()["sections"].as_array().unwrap().clone();
    let skills: Vec<&str> = sections
        .iter()
        .map(|s| s["skill"].as_str().unwrap())
        .collect();
    assert_eq!(skills, ["listening", "reading"]);
    for section in &sections {
        let (id, _) = rows
            .iter()
            .find(|(_, skill)| section["skill"] == skill.as_str())
            .unwrap();
        assert_eq!(section["id"], json!(id));
    }
    assert_eq!(sections[0]["id"], json!(fx.section_id));
    let stranger = Caller::new();
    let theirs = fx.api.send(fx.api.as_user(get(&path), stranger)).await;
    assert_eq!(theirs.status, 404);
    assert!(!theirs.text().contains(&fx.section_id.to_string()));
}

#[tokio::test]
async fn f02_r12_snapshot_carries_choices_and_layout_but_no_key() {
    let spec = TreeSpec::default();
    let fx = finished(&spec).await;
    let reply = snapshot(&fx.api, fx.section_id, fx.owner.user_id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    let groups = body["question_groups"].as_array().unwrap();
    assert_eq!(groups.len(), 4);
    assert_eq!(groups[0]["position"], 1);
    assert_eq!(groups[0]["part"], 1);
    assert_eq!(groups[0]["first_question"], 1);
    assert_eq!(groups[0]["last_question"], 10);
    assert_eq!(groups[0]["instruction"], "Write ONE WORD.");
    assert!(groups[0].get("shared_text").is_none());
    assert!(groups[0].get("options").is_none());
    let question = &body["questions"][0];
    assert_eq!(question["question_group"], 1);
    assert_eq!(
        question["options"],
        json!([{"letter": "A", "text": "Printed A"}])
    );
    assert_eq!(body["questions"][39]["question_group"], 4);
    let text = reply.text();
    for secret in ["SECRET", "\"note\"", "\"evidence\""] {
        assert!(!text.contains(secret), "{secret}");
    }
    let mut keys = BTreeSet::new();
    keys_of(&body, &mut keys);
    for name in FORBIDDEN {
        assert!(!keys.contains(name), "{name}");
    }
}

#[tokio::test]
async fn f02_r12_group_choices_and_text_are_cleaned() {
    let spec = TreeSpec::default();
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let mut audio = Vec::new();
    for part in &spec.audio_parts {
        audio.push((
            *part,
            api.db.insert_audio_file(owner.user_id, "part.wav").await,
        ));
    }
    for (index, (_, file)) in audio.iter().enumerate() {
        sqlx::query("UPDATE files SET sha256 = $2 WHERE id = $1")
            .bind(file)
            .bind(sha(u8::try_from(index).unwrap() + 1))
            .execute(&api.db.pool)
            .await
            .unwrap();
    }
    let mut content = listening_content(&spec, &audio);
    content.groups[0].options = Some(json!([
        {"letter": "A", "text": "first", "extra": "SECRETEXTRA"},
        {"letter": "B", "text": "second"},
    ]));
    content.groups[0].shared_text = Some("Shared".to_owned());
    content.groups[0].instruction = "x".repeat(5000);
    let seed = SeedTest::new("Finished", &spec);
    let seeded = api
        .seed_content(owner.user_id, &seed, &content, audio.clone())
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
    let section = section_of(&api, seeded.test_id).await;
    let reply = snapshot(&api, section, owner.user_id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    let group = &body["question_groups"][0];
    assert_eq!(
        group["options"],
        json!([{"letter": "A", "text": "first"}, {"letter": "B", "text": "second"}])
    );
    assert_eq!(group["shared_text"], "Shared");
    assert_eq!(group["instruction"].as_str().unwrap().chars().count(), 4000);
    assert!(!reply.text().contains("SECRETEXTRA"));
}

async fn topic_label(api: &Api, test: Uuid, part: i16, source: &str, value: &str) {
    sqlx::query(
        "INSERT INTO test_labels (test_id, field, skill, part, first_question, source, value, \
         taxonomy_version, updated_at) VALUES ($1, 'topic', '', $2, 0, $3, $4, 1, now())",
    )
    .bind(test)
    .bind(part)
    .bind(source)
    .bind(value)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

fn topics(body: &Value) -> Vec<Option<&str>> {
    body["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part.get("topic").map(|topic| topic.as_str().unwrap()))
        .collect()
}

#[tokio::test]
async fn f12_r04_snapshot_carries_source_trust_and_topic() {
    let fx = finished(&TreeSpec::default()).await;
    let read = || async {
        let reply = snapshot(&fx.api, fx.section_id, fx.owner.user_id).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    };

    let body = read().await;
    assert_eq!(body["source_kind"], "user_upload");
    assert_eq!(body["trust"], "unverified");
    assert_eq!(topics(&body), [None, None, None, None]);

    // A label of the whole test stands for every part; the owner's label wins over the AI's.
    topic_label(&fx.api, fx.test_id, 0, "ai", "environment").await;
    assert_eq!(topics(&read().await), [Some("environment"); 4]);
    topic_label(&fx.api, fx.test_id, 0, "user", "travel").await;
    assert_eq!(topics(&read().await), [Some("travel"); 4]);

    // A label of one part is closer than the test's.
    topic_label(&fx.api, fx.test_id, 2, "ai", "health").await;
    topic_label(&fx.api, fx.test_id, 3, "ai", "work").await;
    topic_label(&fx.api, fx.test_id, 3, "user", "education").await;
    sqlx::query("UPDATE tests SET source_kind = 'official', trust = 'official' WHERE id = $1")
        .bind(fx.test_id)
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    let body = read().await;
    assert_eq!(
        topics(&body),
        [
            Some("travel"),
            Some("health"),
            Some("education"),
            Some("travel")
        ]
    );
    assert_eq!(body["source_kind"], "official");
    assert_eq!(body["trust"], "official");
}
