#![cfg(test)]

use crate::support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use common::problem::FieldError;
use content::domain::answers::Source;
use content::domain::tree::{
    Answer, AnswerGroup, AnswerOrder, AudioEdit, AudioFile, EditKind, Embed, Evidence, Group,
    Question, SectionContent, Sentence, Skill, Transcript, TranscriptSource, Word, WordLimit,
};
use content::store::tree::{
    AnswerEdit, NewTest, SaveError, StateFilter, answer_history, create_test, create_test_set,
    load_latest_section, load_section_version, lock_version, replace_version_content,
    save_section_draft, set_answer,
};
use serde_json::{Value, json};
use support::Db;
use uuid::Uuid;

const OWNER_A: Uuid = Uuid::from_u128(0x0192_f2a0_0000_7000_8000_0000_0000_00a1);
const OWNER_B: Uuid = Uuid::from_u128(0x0192_f2a0_0000_7000_8000_0000_0000_00b2);

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ielts-ai-test-1")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

fn int(value: &Value, key: &str) -> i32 {
    i32::try_from(value[key].as_i64().unwrap()).unwrap()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap().to_owned()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// Variants, the either-order group index and the evidence sentence ids of one answer.
type Entry = (Vec<String>, Option<usize>, Vec<String>);

/// The AI-written Listening test of 40 questions as a tree, with answers, evidence, book
/// transcripts, two audio edits and one answer of each of the three sources.
fn listening_tree(audio_files: &[Uuid; 4]) -> SectionContent {
    let test = fixture("test.json");
    let answers = fixture("answers.json");
    let transcripts = fixture("transcripts.json");

    let mut sentence_seq: BTreeMap<String, (i32, i32, String)> = BTreeMap::new();
    let mut transcript_list = Vec::new();
    for part in transcripts["parts"].as_array().unwrap() {
        let number = int(part, "number");
        let mut sentences = Vec::new();
        for (index, sentence) in part["sentences"].as_array().unwrap().iter().enumerate() {
            let seq = i32::try_from(index).unwrap() + 1;
            let start = (seq - 1) * 3_000;
            sentence_seq.insert(text(sentence, "id"), (number, seq, text(sentence, "text")));
            let words = if index == 0 {
                vec![Word {
                    text: "Part".to_owned(),
                    start_ms: start,
                    end_ms: start + 400,
                    confidence: Some(0.9),
                }]
            } else {
                Vec::new()
            };
            sentences.push(Sentence {
                text: text(sentence, "text"),
                speaker: sentence["speaker"].as_str().map(str::to_owned),
                start_ms: Some(start),
                end_ms: Some(start + 2_500),
                underlined: sentence["underlined"].as_bool().unwrap(),
                words,
            });
        }
        transcript_list.push(Transcript {
            part: number,
            source: TranscriptSource::Book,
            revision: 1,
            sentences,
        });
    }

    let mut answer_groups: Vec<AnswerGroup> = Vec::new();
    let mut group_names: Vec<String> = Vec::new();
    let mut by_number: BTreeMap<i32, Entry> = BTreeMap::new();
    for answer in answers["answers"].as_array().unwrap() {
        let number = int(answer, "number");
        let variants = strings(&answer["variants"]);
        let evidence_ids = strings(&answer["evidence_sentence_ids"]);
        let group = answer["either_order_group"].as_str().map(|name| {
            let position = group_names
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| {
                    group_names.push(name.to_owned());
                    answer_groups.push(AnswerGroup {
                        questions: Vec::new(),
                        accepted_set: Vec::new(),
                        order: AnswerOrder::Any,
                    });
                    group_names.len() - 1
                });
            answer_groups[position].questions.push(number);
            answer_groups[position]
                .accepted_set
                .extend(variants.clone());
            position
        });
        by_number.insert(number, (variants, group, evidence_ids));
    }

    let items: BTreeMap<i32, &Value> = test["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (int(item, "number"), item))
        .collect();
    let mut groups = Vec::new();
    for (index, group) in test["groups"].as_array().unwrap().iter().enumerate() {
        let part = int(group, "part");
        let first = int(group, "first_question");
        let last = int(group, "last_question");
        let word_limit = group["word_limit"].as_object().map(|limit| WordLimit {
            words: i32::try_from(limit["max_words"].as_i64().unwrap()).unwrap(),
            numbers: i32::from(limit["allow_number"].as_bool().unwrap()),
        });
        let mut questions = Vec::new();
        for number in first..=last {
            let item = items[&number];
            let (variants, answer_group, evidence_ids) = by_number[&number].clone();
            let mut answer_list = vec![Answer {
                source: Source::Original,
                accepted: variants.clone(),
                note: None,
                created_by: None,
                answer_group,
            }];
            if number == 1 {
                answer_list.push(Answer {
                    source: Source::Ai,
                    accepted: vec!["fennimore".to_owned()],
                    note: Some("suggested by a model".to_owned()),
                    created_by: None,
                    answer_group: None,
                });
                answer_list.push(Answer {
                    source: Source::User,
                    accepted: vec!["Fennimore".to_owned(), "Fenimore".to_owned()],
                    note: None,
                    created_by: Some(OWNER_A),
                    answer_group: None,
                });
            }
            let evidence = evidence_ids.first().map(|id| {
                let (_, seq, sentence_text) = &sentence_seq[id];
                let start = (seq - 1) * 3_000;
                Evidence {
                    text: sentence_text.clone(),
                    start_ms: Some(start),
                    end_ms: Some(start + 2_500),
                    align_score: Some(0.93),
                    page_number: Some(5),
                    bbox: Some([0.12, 0.41, 0.8, 0.45]),
                    sentence_seqs: evidence_ids.iter().map(|id| sentence_seq[id].1).collect(),
                }
            });
            questions.push(Question {
                lineage_id: Uuid::now_v7(),
                number,
                part,
                question_type: text(group, "type"),
                prompt: text(item, "prompt"),
                body: item
                    .get("options")
                    .map_or_else(|| json!({}), |options| json!({ "options": options })),
                word_limit,
                flags: if number == 5 {
                    vec!["NEEDS_CHECK_OCR".to_owned()]
                } else {
                    Vec::new()
                },
                answers: answer_list,
                evidence,
            });
        }
        groups.push(Group {
            part,
            position: i32::try_from(index).unwrap() + 1,
            kind: text(group, "type"),
            instruction: text(group, "instruction"),
            shared_text: group["shared_text"].as_str().map(str::to_owned),
            options: group.get("options").filter(|v| !v.is_null()).cloned(),
            first_question: first,
            last_question: last,
            questions,
        });
    }

    SectionContent {
        audio: audio_files
            .iter()
            .zip(1..)
            .map(|(file_id, part)| AudioFile {
                part,
                position: 1,
                file_id: *file_id,
                duration_ms: Some(600_000),
            })
            .collect(),
        groups,
        answer_groups,
        transcripts: transcript_list,
        audio_edits: vec![
            AudioEdit {
                part: 1,
                seq: 1,
                kind: EditKind::Cut,
                start_ms: Some(0),
                end_ms: Some(500_000),
                at_ms: None,
                duration_ms: None,
                undone: false,
            },
            AudioEdit {
                part: 2,
                seq: 1,
                kind: EditKind::Silence,
                start_ms: None,
                end_ms: None,
                at_ms: Some(21_500),
                duration_ms: Some(30_000),
                undone: true,
            },
        ],
        embeds: vec![Embed {
            part: 3,
            provider: "youtube".to_owned(),
            video_id: "dQw4w9WgXcQ".to_owned(),
        }],
    }
    .normalized()
}

async fn audio_files(db: &Db, owner: Uuid) -> [Uuid; 4] {
    [
        db.insert_audio_file(owner, "t1_audio1.wav").await,
        db.insert_audio_file(owner, "t1_audio2.wav").await,
        db.insert_audio_file(owner, "t1_audio3.wav").await,
        db.insert_audio_file(owner, "t1_audio4.wav").await,
    ]
}

async fn new_test(db: &Db, owner: Uuid) -> Uuid {
    let mut tx = db.pool.begin().await.unwrap();
    let id = create_test(
        &mut tx,
        db.ctx(),
        owner,
        &NewTest {
            title: "AI-written test",
            source_kind: "ai_made",
            test_set_id: None,
            number: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn save(
    db: &Db,
    owner: Uuid,
    test_id: Uuid,
    content: &SectionContent,
) -> Result<content::store::tree::SavedSection, SaveError> {
    let mut tx = db.pool.begin().await.unwrap();
    let saved = save_section_draft(
        &mut tx,
        db.ctx(),
        owner,
        test_id,
        Skill::Listening,
        None,
        content,
    )
    .await?;
    tx.commit().await.unwrap();
    Ok(saved)
}

fn codes(errors: &[FieldError]) -> Vec<(String, String)> {
    errors
        .iter()
        .map(|e| (e.field.clone(), e.code.clone()))
        .collect()
}

#[tokio::test]
async fn f01_r01_four_tests_book_listening_saved_and_read_back_equal() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let input = listening_tree(&files);
    assert_eq!(input.question_count(), 40);
    assert_eq!(input.groups.len(), 11);
    assert_eq!(input.answer_groups.len(), 2);

    let mut tx = db.pool.begin().await.unwrap();
    let book = create_test_set(&mut tx, db.ctx(), OWNER_A, "Practice book", "practice")
        .await
        .unwrap();
    let mut tests = Vec::new();
    for number in 1..=4 {
        let id = create_test(
            &mut tx,
            db.ctx(),
            OWNER_A,
            &NewTest {
                title: &format!("Test {number}"),
                source_kind: "practice",
                test_set_id: Some(book),
                number: Some(number),
            },
        )
        .await
        .unwrap();
        tests.push(id);
    }
    tx.commit().await.unwrap();

    let saved = save(&db, OWNER_A, tests[0], &input).await.unwrap();
    assert_eq!(saved.number, 1);
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.question_count, 40);
    assert!(saved.missing_numbers.is_empty());

    let tree = load_section_version(&db.pool, OWNER_A, saved.version_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tree.content, input);
    assert_eq!(tree.question_count, 40);
    assert_eq!(tree.question_hashes.len(), 40);
    assert_eq!(tree.head.test_id, tests[0]);

    for other in &tests[1..] {
        let none = load_latest_section(
            &db.pool,
            OWNER_A,
            *other,
            Skill::Listening,
            StateFilter::Any,
        )
        .await
        .unwrap();
        assert!(none.is_none());
    }
    assert_eq!(db.count("SELECT count(*) FROM questions").await, 40);
    assert_eq!(db.count("SELECT count(*) FROM section_versions").await, 1);
}

#[tokio::test]
async fn f01_r13_test_number_unique_in_a_book_and_foreign_book_refused() {
    let db = Db::new().await;
    let mut tx = db.pool.begin().await.unwrap();
    let book = create_test_set(&mut tx, db.ctx(), OWNER_A, "Book", "practice")
        .await
        .unwrap();
    create_test(
        &mut tx,
        db.ctx(),
        OWNER_A,
        &NewTest {
            title: "Test 1",
            source_kind: "practice",
            test_set_id: Some(book),
            number: Some(1),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = db.pool.begin().await.unwrap();
    let again = create_test(
        &mut tx,
        db.ctx(),
        OWNER_A,
        &NewTest {
            title: "Test 1 again",
            source_kind: "practice",
            test_set_id: Some(book),
            number: Some(1),
        },
    )
    .await;
    assert!(again.is_err());
    drop(tx);

    let mut tx = db.pool.begin().await.unwrap();
    let foreign = create_test(
        &mut tx,
        db.ctx(),
        OWNER_B,
        &NewTest {
            title: "Test 2",
            source_kind: "practice",
            test_set_id: Some(book),
            number: Some(2),
        },
    )
    .await;
    assert!(foreign.is_err());
    drop(tx);

    let mut tx = db.pool.begin().await.unwrap();
    let no_number = create_test(
        &mut tx,
        db.ctx(),
        OWNER_A,
        &NewTest {
            title: "Unnumbered",
            source_kind: "practice",
            test_set_id: Some(book),
            number: None,
        },
    )
    .await;
    assert!(no_number.is_err());
    assert_eq!(db.count("SELECT count(*) FROM tests").await, 1);
}

#[tokio::test]
async fn f01_r28_save_after_lock_makes_version_two_and_version_one_is_unchanged() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let input = listening_tree(&files);
    let test_id = new_test(&db, OWNER_A).await;
    let one = save(&db, OWNER_A, test_id, &input).await.unwrap();

    let mut tx = db.pool.begin().await.unwrap();
    assert!(
        lock_version(&mut tx, db.ctx(), OWNER_A, one.version_id)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
    let mut tx = db.pool.begin().await.unwrap();
    assert!(
        !lock_version(&mut tx, db.ctx(), OWNER_A, one.version_id)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();

    let mut changed = input.clone();
    changed.groups[0].questions[0].answers[0].accepted = vec!["Smith".to_owned()];
    let two = save(&db, OWNER_A, test_id, &changed).await.unwrap();
    assert_eq!(two.number, 2);
    assert_eq!(two.revision, 1);
    assert_ne!(two.version_id, one.version_id);

    let first = load_section_version(&db.pool, OWNER_A, one.version_id)
        .await
        .unwrap()
        .unwrap();
    let second = load_section_version(&db.pool, OWNER_A, two.version_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.content, input);
    assert!(first.head.locked_at.is_some());
    assert_eq!(
        second.content.groups[0].questions[0].answers[0].accepted,
        ["Smith"]
    );

    let mut tx = db.pool.begin().await.unwrap();
    let locked =
        replace_version_content(&mut tx, db.ctx(), OWNER_A, one.version_id, &changed).await;
    assert!(matches!(locked, Err(SaveError::VersionLocked)));
    drop(tx);
    let mut tx = db.pool.begin().await.unwrap();
    let answer = set_answer(
        &mut tx,
        db.ctx(),
        OWNER_A,
        one.version_id,
        &AnswerEdit {
            number: 1,
            source: Source::User,
            accepted: &["x".to_owned()],
            note: None,
            created_by: Some(OWNER_A),
        },
    )
    .await;
    assert!(matches!(answer, Err(SaveError::VersionLocked)));
    drop(tx);
    let again = load_section_version(&db.pool, OWNER_A, one.version_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(again.content, input);

    let latest = load_latest_section(
        &db.pool,
        OWNER_A,
        test_id,
        Skill::Listening,
        StateFilter::Complete,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(latest.head.version_id, one.version_id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f01_r28_only_one_draft_per_section_and_two_saves_at_once_make_one_draft() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let input = listening_tree(&files);
    let test_id = new_test(&db, OWNER_A).await;

    let run = |db: &Db, input: SectionContent| {
        let pool = db.pool.clone();
        let ids = db.ids.clone();
        let now = db.now();
        async move {
            let mut tx = pool.begin().await.unwrap();
            let ctx = content::store::Ctx {
                now,
                ids: ids.as_ref(),
            };
            let saved = save_section_draft(
                &mut tx,
                ctx,
                OWNER_A,
                test_id,
                Skill::Listening,
                None,
                &input,
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
            saved
        }
    };
    let (a, b) = tokio::join!(run(&db, input.clone()), run(&db, input.clone()));
    assert_eq!(a.version_id, b.version_id);
    let mut revisions = [a.revision, b.revision];
    revisions.sort_unstable();
    assert_eq!(revisions, [1, 2]);
    assert_eq!(
        db.count("SELECT count(*) FROM section_versions WHERE state = 'draft'")
            .await,
        1
    );
    assert_eq!(db.count("SELECT count(*) FROM questions").await, 40);
    let revision: i32 = sqlx::query_scalar("SELECT revision FROM section_versions")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(revision, 2);

    let second_draft = sqlx::query(
        "INSERT INTO section_versions (id, section_id, number, state, revision, created_at) \
         SELECT $1, section_id, 9, 'draft', 1, now() FROM section_versions",
    )
    .bind(Uuid::now_v7())
    .execute(&db.pool)
    .await;
    assert!(second_draft.is_err());
}

#[tokio::test]
async fn f01_r05_section_with_question_37_missing_is_stored_and_reports_the_gap() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let mut input = listening_tree(&files);
    for group in &mut input.groups {
        group.questions.retain(|q| q.number != 37);
    }
    for group in &mut input.answer_groups {
        group.questions.retain(|q| *q != 37);
    }
    let test_id = new_test(&db, OWNER_A).await;
    let saved = save(&db, OWNER_A, test_id, &input).await.unwrap();
    assert_eq!(saved.question_count, 39);
    assert_eq!(saved.missing_numbers, [37]);
    let tree = load_section_version(&db.pool, OWNER_A, saved.version_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tree.question_count, 39);
    assert_eq!(tree.missing_numbers, [37]);
    assert_eq!(tree.content, input);
}

#[tokio::test]
async fn f01_r01_invalid_trees_are_refused_with_field_errors() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let base = listening_tree(&files);
    let test_id = new_test(&db, OWNER_A).await;

    let mut duplicate = base.clone();
    duplicate.groups[0].questions[1].number = 1;
    let mut outside = base.clone();
    outside.groups[0].questions[0].number = 20;
    let mut wrong_part = base.clone();
    wrong_part.groups[0].questions[0].part = 2;
    let mut order = base.clone();
    order.groups[0].questions[2]
        .evidence
        .as_mut()
        .unwrap()
        .end_ms = Some(0);
    let mut past = base.clone();
    past.groups[0].questions[2]
        .evidence
        .as_mut()
        .unwrap()
        .end_ms = Some(600_001);
    let mut variants = base.clone();
    variants.groups[0].questions[3].answers[0].accepted =
        (0..21).map(|n| format!("v{n}")).collect();
    let mut body = base.clone();
    body.groups[0].questions[4].body = json!({"text": "x".repeat(17 * 1024)});
    let mut many = base.clone();
    many.groups[0].questions = (1..=301)
        .map(|n| {
            let mut q = base.groups[0].questions[0].clone();
            q.number = n;
            q
        })
        .collect();

    let cases: Vec<(&str, SectionContent, (&str, &str))> = vec![
        (
            "duplicate",
            duplicate,
            ("groups[0].questions[1].number", "DUPLICATE_NUMBER"),
        ),
        (
            "outside",
            outside,
            ("groups[0].questions[0].number", "NOT_IN_GROUP_RANGE"),
        ),
        (
            "part",
            wrong_part,
            ("groups[0].questions[0].part", "PART_MISMATCH"),
        ),
        (
            "order",
            order,
            ("groups[0].questions[2].evidence.end_ms", "MARK_ORDER"),
        ),
        (
            "past",
            past,
            (
                "groups[0].questions[2].evidence.end_ms",
                "MARK_OUT_OF_RANGE",
            ),
        ),
        (
            "variants",
            variants,
            (
                "groups[0].questions[3].answers[0].accepted",
                "TOO_MANY_VARIANTS",
            ),
        ),
        (
            "body",
            body,
            ("groups[0].questions[4].body", "BODY_TOO_LARGE"),
        ),
        ("many", many, ("questions", "TOO_MANY")),
    ];
    for (name, content, (field, code)) in cases {
        match save(&db, OWNER_A, test_id, &content).await {
            Err(SaveError::Invalid(errors)) => {
                assert!(
                    codes(&errors).contains(&(field.to_owned(), code.to_owned())),
                    "{name}: {errors:?}"
                );
            }
            other => panic!("{name}: expected a refusal, got {other:?}"),
        }
    }
    assert_eq!(db.count("SELECT count(*) FROM sections").await, 0);
    assert_eq!(db.count("SELECT count(*) FROM questions").await, 0);
}

#[tokio::test]
async fn f01_r08_answer_history_keeps_old_rows_and_one_current_per_source() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let input = listening_tree(&files);
    let test_id = new_test(&db, OWNER_A).await;
    let saved = save(&db, OWNER_A, test_id, &input).await.unwrap();

    for text in ["first", "second", "third"] {
        let mut tx = db.pool.begin().await.unwrap();
        set_answer(
            &mut tx,
            db.ctx(),
            OWNER_A,
            saved.version_id,
            &AnswerEdit {
                number: 2,
                source: Source::User,
                accepted: &[text.to_owned()],
                note: Some("edited"),
                created_by: Some(OWNER_A),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let history = answer_history(&db.pool, OWNER_A, saved.version_id, 2)
        .await
        .unwrap();
    let users: Vec<_> = history
        .iter()
        .filter(|r| r.source == Source::User)
        .collect();
    assert_eq!(users.len(), 3);
    assert_eq!(
        users.iter().filter(|r| r.superseded_at.is_some()).count(),
        2
    );
    assert_eq!(users[2].accepted, ["third"]);
    assert!(users[2].superseded_at.is_none());
    assert_eq!(
        history
            .iter()
            .filter(|r| r.source == Source::Original)
            .count(),
        1
    );

    let tree = load_section_version(&db.pool, OWNER_A, saved.version_id)
        .await
        .unwrap()
        .unwrap();
    let question = &tree.content.groups[0].questions[1];
    let user = question
        .answers
        .iter()
        .find(|a| a.source == Source::User)
        .unwrap();
    assert_eq!(user.accepted, ["third"]);
    assert_eq!(tree.head.revision, 4);

    let second_current = sqlx::query(
        "INSERT INTO answers (id, question_id, source, accepted, created_by, created_at) \
         SELECT $1, question_id, 'user', '[\"x\"]'::jsonb, created_by, now() FROM answers \
         WHERE source = 'user' AND superseded_at IS NULL LIMIT 1",
    )
    .bind(Uuid::now_v7())
    .execute(&db.pool)
    .await;
    assert!(second_current.is_err());

    let empty = {
        let mut tx = db.pool.begin().await.unwrap();
        set_answer(
            &mut tx,
            db.ctx(),
            OWNER_A,
            saved.version_id,
            &AnswerEdit {
                number: 2,
                source: Source::User,
                accepted: &[],
                note: None,
                created_by: None,
            },
        )
        .await
    };
    assert!(matches!(empty, Err(SaveError::Invalid(_))));
}

#[tokio::test]
async fn f01_r19_reads_are_scoped_to_the_owner() {
    let db = Db::new().await;
    let files = audio_files(&db, OWNER_A).await;
    let input = listening_tree(&files);
    let test_id = new_test(&db, OWNER_A).await;
    let saved = save(&db, OWNER_A, test_id, &input).await.unwrap();

    let foreign = load_section_version(&db.pool, OWNER_B, saved.version_id)
        .await
        .unwrap();
    let unknown = load_section_version(&db.pool, OWNER_A, Uuid::now_v7())
        .await
        .unwrap();
    assert!(foreign.is_none());
    assert!(unknown.is_none());
    let latest = load_latest_section(
        &db.pool,
        OWNER_B,
        test_id,
        Skill::Listening,
        StateFilter::Any,
    )
    .await
    .unwrap();
    assert!(latest.is_none());
    assert!(
        answer_history(&db.pool, OWNER_B, saved.version_id, 1)
            .await
            .unwrap()
            .is_empty()
    );

    let mut tx = db.pool.begin().await.unwrap();
    let write = save_section_draft(
        &mut tx,
        db.ctx(),
        OWNER_B,
        test_id,
        Skill::Listening,
        None,
        &input,
    )
    .await;
    assert!(matches!(write, Err(SaveError::NotFound)));
    drop(tx);
    let mut tx = db.pool.begin().await.unwrap();
    let lock = lock_version(&mut tx, db.ctx(), OWNER_B, saved.version_id).await;
    assert!(matches!(lock, Err(SaveError::NotFound)));
    drop(tx);
    let own = load_section_version(&db.pool, OWNER_A, saved.version_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(own.content, input);
}

#[tokio::test]
async fn t1_24_migration_runs_twice_and_passes_the_lint() {
    let db = Db::new().await;
    let before: i64 = db.count("SELECT count(*) FROM _sqlx_migrations").await;
    let applied = common::db::run_service_migrations(&db.pool, &content::migrator())
        .await
        .unwrap();
    assert_eq!(applied, 0);
    assert_eq!(
        db.count("SELECT count(*) FROM _sqlx_migrations").await,
        before
    );

    let services = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let violations = common::db::lint::check_services_folder(&services).unwrap();
    assert!(violations.is_empty(), "{violations:?}");
}
