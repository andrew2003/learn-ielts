//! What `learning` reads to pick a guided listening part: the parts of the user's own tests and
//! the sentences words are picked from, without any answer word (F03-R04, F03-R18, F03-R23).

#![cfg(test)]

use crate::support;

use content::domain::answers::Source;
use content::domain::tree::{
    AnswerGroup, AnswerOrder, Evidence, SectionContent, Sentence, Transcript, TranscriptSource,
};
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, answer, get, listening_content, post};
use uuid::Uuid;

struct Own {
    test_id: Uuid,
    version_id: Uuid,
    section_id: Uuid,
}

fn sentence(text: &str) -> Sentence {
    Sentence {
        text: text.to_owned(),
        speaker: None,
        start_ms: Some(1_000),
        end_ms: Some(2_000),
        underlined: false,
        words: Vec::new(),
    }
}

fn transcript(part: i32, sentences: &[&str]) -> Transcript {
    Transcript {
        part,
        source: TranscriptSource::Book,
        revision: 1,
        sentences: sentences.iter().map(|text| sentence(text)).collect(),
    }
}

fn evidence(seqs: &[i32]) -> Evidence {
    Evidence {
        text: "evidence".to_owned(),
        start_ms: None,
        end_ms: None,
        align_score: None,
        page_number: None,
        bbox: None,
        sentence_seqs: seqs.to_vec(),
    }
}

async fn section_of(api: &Api, test_id: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

/// A complete Listening test of `owner` with audio on `audio_parts`, changed by `edit`.
async fn seed_with(
    api: &Api,
    owner: Uuid,
    audio_parts: &[i32],
    edit: impl FnOnce(&mut SectionContent),
) -> Own {
    let spec = TreeSpec {
        audio_parts: audio_parts.to_vec(),
        ..TreeSpec::default()
    };
    let mut audio = Vec::new();
    for part in audio_parts {
        audio.push((*part, api.db.insert_audio_file(owner, "part.wav").await));
    }
    let mut content = listening_content(&spec, &audio);
    edit(&mut content);
    let seeded = api
        .seed_content(owner, &SeedTest::new("Own test", &spec), &content, audio)
        .await;
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner, seeded.version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(seeded.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    Own {
        section_id: section_of(api, seeded.test_id).await,
        test_id: seeded.test_id,
        version_id: seeded.version_id,
    }
}

async fn seed(api: &Api, owner: Uuid, audio_parts: &[i32]) -> Own {
    seed_with(api, owner, audio_parts, |_| {}).await
}

async fn parts(api: &Api, issuer: &str, user: Uuid, part: &str) -> Reply {
    api.send(api.as_service(
        get(&format!(
            "/internal/v1/listening/parts?user_id={user}&part={part}"
        )),
        issuer,
    ))
    .await
}

async fn keyword_source(api: &Api, issuer: &str, user: Uuid, section_id: Uuid, part: i32) -> Reply {
    api.send(api.as_service(
        get(&format!(
            "/internal/v1/sections/{section_id}/keyword-source?user_id={user}&part={part}"
        )),
        issuer,
    ))
    .await
}

fn listed(reply: &Reply) -> Vec<Value> {
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["items"].as_array().unwrap().clone()
}

fn sections(reply: &Reply) -> Vec<Uuid> {
    listed(reply)
        .iter()
        .map(|item| Uuid::parse_str(item["section_id"].as_str().unwrap()).unwrap())
        .collect()
}

fn texts(reply: &Reply) -> Vec<String> {
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()["sentences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sentence| sentence["text"].as_str().unwrap().to_owned())
        .collect()
}

fn words(reply: &Reply) -> Vec<String> {
    texts(reply)
        .iter()
        .flat_map(|text| {
            text.split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty())
                .map(str::to_lowercase)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[tokio::test]
async fn content_keyword_source_and_parts_list_only_the_users_own_readable_sections() {
    let api = Api::with_memory().await;
    let owner = Caller::new().user_id;
    let other = Caller::new().user_id;
    let first = seed(&api, owner, &[1, 2]).await;
    let second = seed(&api, owner, &[1]).await;
    let deleted = seed(&api, owner, &[1]).await;
    let withdrawn = seed(&api, owner, &[1]).await;
    let drafted = api
        .seed_draft(owner, &SeedTest::new("Draft", &TreeSpec::default()))
        .await;
    let draft_section = section_of(&api, drafted.test_id).await;
    seed(&api, other, &[1]).await;
    sqlx::query("UPDATE tests SET deleted_at = now() WHERE id = $1")
        .bind(deleted.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tests SET withdrawn_at = now() WHERE id = $1")
        .bind(withdrawn.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();

    let reply = parts(&api, "learning", owner, "1").await;
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    assert_eq!(sections(&reply), [first.section_id, second.section_id]);
    let item = &listed(&reply)[0];
    assert_eq!(item["test_id"], json!(first.test_id));
    assert_eq!(item["version_id"], json!(first.version_id));
    assert_eq!(item["source"], "own");
    assert_eq!(item["level"], Value::Null);
    assert_eq!(item["has_transcript"], false);
    assert_eq!(item["done"], false);
    assert_eq!(item["number"], Value::Null);
    assert!(item["created_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(
        sections(&parts(&api, "learning", owner, "2").await),
        [first.section_id],
        "a part without audio is not listed"
    );
    assert!(listed(&parts(&api, "learning", owner, "3").await).is_empty());

    sqlx::query(
        "INSERT INTO section_done (user_id, attempt_id, section_id, skill, mode, graded_at) \
         VALUES ($1, $2, $3, 'listening', 'practice', now())",
    )
    .bind(owner)
    .bind(Uuid::now_v7())
    .bind(first.section_id)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let reply = parts(&api, "learning", owner, "1").await;
    assert_eq!(sections(&reply), [second.section_id, first.section_id]);
    assert_eq!(listed(&reply)[1]["done"], true);

    let ok = keyword_source(&api, "learning", owner, first.section_id, 1).await;
    assert_eq!(ok.status, 200, "{}", ok.text());
    assert_eq!(ok.header("cache-control").as_deref(), Some("no-store"));
    assert_eq!(
        ok.json(),
        json!({"section_id": first.section_id, "version_id": first.version_id, "sentences": []}),
        "no transcript is an empty list"
    );
    for (user, section, part) in [
        (other, first.section_id, 1),
        (owner, deleted.section_id, 1),
        (owner, withdrawn.section_id, 1),
        (owner, draft_section, 1),
        (owner, second.section_id, 2),
        (owner, Uuid::now_v7(), 1),
    ] {
        let denied = keyword_source(&api, "learning", user, section, part).await;
        assert_eq!(denied.status, 404, "{}", denied.text());
        assert_eq!(denied.code(), "NOT_FOUND");
    }

    for issuer in ["practice", "gateway", "ai-media"] {
        assert_eq!(parts(&api, issuer, owner, "1").await.status, 403);
        assert_eq!(
            keyword_source(&api, issuer, owner, first.section_id, 1)
                .await
                .status,
            403
        );
    }
    for part in ["0", "5", "x", ""] {
        assert_eq!(
            parts(&api, "learning", owner, part).await.status,
            422,
            "{part}"
        );
    }
    let missing = api
        .send(api.as_service(get("/internal/v1/listening/parts?part=1"), "learning"))
        .await;
    assert_eq!(missing.status, 422);
}

#[tokio::test]
async fn f03_r04_ai_lessons_are_listed_with_their_level_and_their_unmarked_transcript() {
    let api = Api::with_memory().await;
    let user = Caller::new().user_id;
    let lesson: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/ai-lessons/lesson-2.json"
    ))
    .unwrap();
    let stored = api
        .send(api.as_service(
            post("/internal/v1/ai-sections").json(&json!({
                "user_id": user, "job_id": Uuid::now_v7(), "lesson": lesson
            })),
            "ai-media",
        ))
        .await;
    assert_eq!(stored.status, 201, "{}", stored.text());
    let ids = stored.json();
    let section_id = Uuid::parse_str(ids["section_id"].as_str().unwrap()).unwrap();
    let version_id = Uuid::parse_str(ids["version_id"].as_str().unwrap()).unwrap();
    assert!(
        listed(&parts(&api, "learning", user, "1").await).is_empty(),
        "no audio yet"
    );
    let file = api.db.insert_audio_file(user, "lesson.wav").await;
    sqlx::query(
        "INSERT INTO section_audio (section_version_id, part, position, file_id, duration_ms) \
         VALUES ($1, 1, 1, $2, 60000)",
    )
    .bind(version_id)
    .bind(file)
    .execute(&api.db.pool)
    .await
    .unwrap();

    let items = listed(&parts(&api, "learning", user, "1").await);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["source"], "ai_made");
    assert_eq!(items[0]["level"], lesson["level"]);
    assert_eq!(items[0]["has_transcript"], true);

    let reply = keyword_source(&api, "learning", user, section_id, 1).await;
    assert!(
        !texts(&reply).is_empty(),
        "a transcript without marks is used"
    );
}

/// The answers of part 1 in [`answers_tree`], and words that only an answer would show.
const ANSWER_WORDS: [&str; 9] = [
    "library",
    "libraries",
    "zebra",
    "harbour",
    "passport",
    "passports",
    "church",
    "fountain",
    "hunt",
];

fn answers_tree(content: &mut SectionContent, owner: Uuid) {
    content.transcripts = vec![
        transcript(
            1,
            &[
                "The Library opens early; other libraries close late.",
                "Ask for the ZEBRA crossing near the harbour.",
                "Bring passports and a toothbrush.",
                "Meet at the fountain beside the church.",
                "Nothing in this sentence is marked.",
                "My name is H, U, N, T. and I am new.",
                "The fee is 1,500 pounds.",
            ],
        ),
        transcript(2, &["Another part talks about gardens."]),
    ];
    content.answer_groups = vec![AnswerGroup {
        questions: vec![4, 5],
        accepted_set: vec!["church".to_owned(), "fountain".to_owned()],
        order: AnswerOrder::Any,
    }];
    let mut correction = answer(Source::User, &["zebra"]);
    correction.created_by = Some(owner);
    for group in &mut content.groups {
        for question in &mut group.questions {
            let (answers, seqs): (Vec<_>, &[i32]) = match question.number {
                1 => (vec![answer(Source::Original, &["library"])], &[1]),
                2 => (
                    vec![
                        answer(Source::Original, &["the harbour"]),
                        correction.clone(),
                    ],
                    &[2],
                ),
                3 => (vec![answer(Source::Ai, &["passport"])], &[3]),
                4 | 5 => (Vec::new(), &[4]),
                6 => (vec![answer(Source::Original, &["Hunt"])], &[6]),
                7 => (vec![answer(Source::Original, &["1500"])], &[7]),
                _ => continue,
            };
            question.answers = answers;
            question.evidence = Some(evidence(seqs));
        }
    }
}

#[tokio::test]
async fn f03_r18_content_removes_answer_words_from_the_keyword_source() {
    let api = Api::with_memory().await;
    let owner = Caller::new().user_id;
    let own = seed_with(&api, owner, &[1, 2], |content| answers_tree(content, owner)).await;

    let reply = keyword_source(&api, "learning", owner, own.section_id, 1).await;
    let found = words(&reply);
    for word in ANSWER_WORDS {
        assert!(!found.contains(&word.to_owned()), "{word}: {found:?}");
    }
    for gone in ["h", "u", "n", "t", "1", "500"] {
        assert!(!found.contains(&gone.to_owned()), "{gone}: {found:?}");
    }
    let body = reply.text().to_lowercase();
    for word in [
        "library", "zebra", "harbour", "passport", "church", "fountain",
    ] {
        assert!(!body.contains(word), "{word}");
    }
    for kept in [
        "opens",
        "crossing",
        "toothbrush",
        "beside",
        "name",
        "pounds",
    ] {
        assert!(found.contains(&kept.to_owned()), "{kept}: {found:?}");
    }
    assert!(!found.contains(&"nothing".to_owned()), "unmarked sentence");
    assert!(!found.contains(&"gardens".to_owned()), "another part");
    let ids: Vec<Value> = reply.json()["sentences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sentence| sentence["id"].clone())
        .collect();
    assert_eq!(ids.len(), 6);
    assert!(
        ids.iter()
            .all(|id| Uuid::parse_str(id.as_str().unwrap()).is_ok())
    );

    let unmarked = keyword_source(&api, "learning", owner, own.section_id, 2).await;
    assert_eq!(
        texts(&unmarked),
        ["Another part talks about gardens."],
        "with no sentence marked, every sentence of the part"
    );
}
