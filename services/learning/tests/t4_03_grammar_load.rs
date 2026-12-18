//! The grammar lesson file contract, the loader and the release by batch (F08-R02, R08, R12).

#![cfg(test)]

use crate::support::Db;
use crate::support::grammar_files::{self as files, Content, KINDS};

use common::events::UuidV7Generator;
use learning::grammar::LessonState;
use learning::grammar::loader::{self, Folder, LoadError};
use learning::grammar::{ExerciseKind, ExerciseState, Origin};
use learning::store::grammar::{
    ExerciseInserted, NewExercise, active_exercises, insert_exercise, lesson_overview,
    published_lesson, topic_map,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

fn problems(content: &Content) -> Vec<String> {
    match loader::check_folder(content.path()) {
        Ok(_) => Vec::new(),
        Err(found) => found.iter().map(ToString::to_string).collect(),
    }
}

fn folder(content: &Content) -> Folder {
    loader::check_folder(content.path()).unwrap_or_else(|found| panic!("{found:?}"))
}

const LESSON: &str = "topics/GR-1-01.json";

#[test]
fn f08_r02_a_valid_folder_has_no_problem() {
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    let found = folder(&content);
    assert_eq!(found.topics.len(), 2);
    assert_eq!(found.lessons.len(), 2);
    assert!(
        found
            .lessons
            .iter()
            .all(|lesson| lesson.exercises.len() == 12)
    );
    assert_eq!(
        loader::ok_line(&found),
        "ok: 2 topics in the map, 2 lesson files"
    );
}

struct Case {
    name: &'static str,
    change: fn(&mut Value),
    place: &'static str,
    /// What the line is looked up by: a needle and which match (from 1) of it.
    at: (&'static str, usize),
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "missing field",
            change: |v| {
                v.as_object_mut().unwrap().remove("use_task");
            },
            place: "use_task",
            at: ("{", 1),
        },
        Case {
            name: "unknown field",
            change: |v| v["extra"] = json!(1),
            place: "extra",
            at: ("\"extra\"", 1),
        },
        Case {
            name: "wrong type",
            change: |v| v["version"] = json!("1"),
            place: "version",
            at: ("\"version\"", 1),
        },
        Case {
            name: "bad code shape",
            change: |v| v["code"] = json!("GR-5-01"),
            place: "code",
            at: ("GR-5-01", 1),
        },
        Case {
            name: "file name differs from code",
            change: |v| files::recode(v, "GR-1-02"),
            place: "code",
            at: ("\"code\"", 1),
        },
        Case {
            name: "level differs from code",
            change: |v| v["level"] = json!(2),
            place: "level",
            at: ("\"level\"", 1),
        },
        Case {
            name: "title differs from map",
            change: |v| v["title"]["en"] = json!("Other"),
            place: "title",
            at: ("\"title\": {", 1),
        },
        Case {
            name: "unknown error code",
            change: |v| v["exercises"][2]["error_code"] = json!("TEN-09"),
            place: "exercises[2].error_code",
            at: ("TEN-09", 1),
        },
        Case {
            name: "own_sentence",
            change: |v| v["exercises"][0]["kind"] = json!("own_sentence"),
            place: "exercises[0].kind",
            at: ("own_sentence", 1),
        },
        Case {
            name: "11 exercises",
            change: |v| {
                v["exercises"].as_array_mut().unwrap().pop();
            },
            place: "exercises",
            at: ("\"exercises\"", 1),
        },
        Case {
            name: "2 kinds",
            change: |v| {
                v["exercises"] =
                    files::exercises("GR-1-01", &["choose_answer", "fill_blank"].repeat(6))
            },
            place: "exercises",
            at: ("\"exercises\"", 1),
        },
        Case {
            name: "repeated id",
            change: |v| v["exercises"][3]["id"] = v["exercises"][2]["id"].clone(),
            place: "exercises[3].id",
            at: ("GR-1-01-E03", 2),
        },
        Case {
            name: "rule of 121 words",
            change: |v| v["rule"]["en"] = json!("word ".repeat(121)),
            place: "rule.en",
            at: ("\"en\": \"word word", 1),
        },
        Case {
            name: "accepted equals distractor",
            change: |v| {
                v["exercises"][0]["distractors"][1] = json!("Goes.");
                v["exercises"][0]["options"][2] = json!("Goes.");
            },
            place: "exercises[0].distractors[1]",
            at: ("\"Goes.\"", 1),
        },
        Case {
            name: "options differ",
            change: |v| v["exercises"][0]["options"][0] = json!("x"),
            place: "exercises[0].options",
            at: ("\"options\"", 1),
        },
        Case {
            name: "fill_blank without a gap",
            change: |v| v["exercises"][4]["text"] = json!("no gap here"),
            place: "exercises[4].text",
            at: ("no gap here", 1),
        },
        Case {
            name: "fill_blank with two gaps",
            change: |v| v["exercises"][4]["text"] = json!("a ___ b ___ c"),
            place: "exercises[4].text",
            at: ("a ___ b", 1),
        },
        Case {
            name: "fix_error text accepted",
            change: |v| v["exercises"][7]["text"] = json!("she goes home"),
            place: "exercises[7].text",
            at: ("she goes home", 1),
        },
        Case {
            name: "reorder drops a piece",
            change: |v| v["exercises"][8]["accepted"][0] = json!("The water is cold."),
            place: "exercises[8].accepted[0]",
            at: ("The water is cold.", 1),
        },
        Case {
            name: "reorder repeats a piece",
            change: |v| {
                v["exercises"][8]["accepted"][0] = json!("The water water in this river is cold.")
            },
            place: "exercises[8].accepted[0]",
            at: ("water water", 1),
        },
        Case {
            name: "combine with one sentence",
            change: |v| v["exercises"][10]["text"] = json!("I was tired and I went to bed."),
            place: "exercises[10].text",
            at: ("I was tired and", 1),
        },
        Case {
            name: "options on fill_blank",
            change: |v| v["exercises"][4]["options"] = json!(["a"]),
            place: "exercises[4].options",
            at: ("\"options\"", 5),
        },
        Case {
            name: "NUL character",
            change: |v| v["examples"][0]["sentence"] = json!("a\u{0}b"),
            place: "examples[0].sentence",
            at: ("\\u0000", 1),
        },
        Case {
            name: "http source",
            change: |v| v["sources"][0]["url"] = json!("http://example.org"),
            place: "sources[0].url",
            at: ("http://example.org", 1),
        },
        Case {
            name: "oversize exercise",
            change: |v| v["exercises"][11]["explanation"]["en"] = json!("x".repeat(17_000)),
            place: "exercises[11]",
            at: ("\"accepted\"", 12),
        },
        Case {
            name: "reviewer on ai_checked",
            change: |v| v["reviewer"] = json!("Ms Lan"),
            place: "reviewer",
            at: ("\"reviewer\"", 1),
        },
        Case {
            name: "version 0",
            change: |v| v["version"] = json!(0),
            place: "version",
            at: ("\"version\"", 1),
        },
    ]
}

#[test]
fn f08_r02_each_broken_rule_names_file_line_and_place() {
    for case in cases() {
        let content = Content::standard(&["GR-1-01", "GR-1-02"]);
        std::fs::remove_file(content.path().join("topics/GR-1-02.json")).unwrap();
        content.edit(LESSON, case.change);
        let found = problems(&content);
        assert_eq!(found.len(), 1, "{}: {found:?}", case.name);
        let line = match case.at {
            ("{", 1) => 1,
            ("\"accepted\"", 12) => content.line_of(LESSON, "\"accepted\"", 12) - 1,
            (needle, nth) => content.line_of(LESSON, needle, nth),
        };
        assert!(
            found[0].starts_with(&format!("{LESSON}:{line}: {}: ", case.place)),
            "{}: {} (wanted line {line})",
            case.name,
            found[0]
        );
    }
}

#[test]
fn f08_r02_known_lines_of_the_first_lesson_lines() {
    let content = Content::standard(&["GR-1-01"]);
    content.edit(LESSON, |v| v["version"] = json!("1"));
    let text = content.text(LESSON);
    assert!(text.starts_with("{\n  \"code\": \"GR-1-01\",\n  \"common_mistakes\": ["));
    let found = problems(&content);
    let line = text
        .lines()
        .position(|l| l.starts_with("  \"version\""))
        .unwrap()
        + 1;
    assert_eq!(
        found,
        [format!(
            "{LESSON}:{line}: version: must be a whole number from 1"
        )]
    );
}

#[test]
fn f08_r02_invalid_json_reports_line_and_column() {
    let content = Content::standard(&["GR-1-01"]);
    let text = content.text(LESSON);
    let lines: Vec<&str> = text.lines().collect();
    content.write_text(LESSON, &lines[..lines.len() - 3].join("\n"));
    let found = problems(&content);
    assert_eq!(found.len(), 1);
    assert!(found[0].starts_with(&format!("{LESSON}:")), "{found:?}");
    assert!(found[0].contains(": not valid JSON: "), "{found:?}");
    let parts: Vec<&str> = found[0].splitn(4, ':').collect();
    assert!(parts[1].parse::<usize>().is_ok() && parts[2].parse::<usize>().is_ok());
}

#[test]
fn f08_r02_every_problem_is_listed_not_only_the_first() {
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    content.edit(LESSON, |v| {
        v["version"] = json!("1");
        v["exercises"][0]["error_code"] = json!("TEN-09");
        v["sources"][0]["url"] = json!("http://x.org");
    });
    content.edit("topics/GR-1-02.json", |v| v["level"] = json!(3));
    let found = problems(&content);
    assert_eq!(found.len(), 4, "{found:?}");
    let order: Vec<(&str, usize)> = found
        .iter()
        .map(|line| {
            let mut parts = line.split(':');
            (
                parts.next().unwrap(),
                parts.next().unwrap().parse().unwrap(),
            )
        })
        .collect();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);
    assert_eq!(order[3].0, "topics/GR-1-02.json");
}

#[test]
fn f08_r02_map_rules() {
    let case = |name: &str, change: fn(&mut Value), expect: &[&str]| {
        let content = Content::standard(&["GR-1-01", "GR-1-02", "GR-1-03"]);
        content.edit("topic-map.json", change);
        let found = problems(&content).join("\n");
        for text in expect {
            assert!(found.contains(text), "{name}: {text} not in\n{found}");
        }
        assert!(found.starts_with("topic-map.json:"), "{name}: {found}");
    };
    case(
        "duplicate",
        |v| v["topics"][2]["code"] = json!("GR-1-02"),
        &["topics[2].code: code is repeated"],
    );
    case(
        "sorted",
        |v| {
            v["topics"].as_array_mut().unwrap().swap(0, 1);
        },
        &["topics[1].code: topics must be sorted by code"],
    );
    case(
        "prerequisite missing",
        |v| v["topics"][1]["prerequisites"] = json!(["GR-1-09"]),
        &["topics[1].prerequisites[0]: must be a topic that comes earlier"],
    );
    case(
        "prerequisite later",
        |v| v["topics"][1]["prerequisites"] = json!(["GR-1-03"]),
        &["topics[1].prerequisites[0]: must be a topic that comes earlier"],
    );
    case(
        "bad code",
        |v| v["topics"][1]["code"] = json!("GR-1-00"),
        &["topics[1].code: must look like GR-1-01"],
    );
    case(
        "unknown error code",
        |v| v["topics"][0]["error_codes"] = json!(["TEN-09"]),
        &["topics[0].error_codes[0]: is not in error-codes.json"],
    );
    case(
        "long title",
        |v| v["topics"][0]["title"]["vi"] = json!("x".repeat(121)),
        &["topics[0].title.vi: is longer than 120"],
    );

    let content = Content::standard(&["GR-1-01"]);
    let many: Vec<Value> = (1..=21)
        .map(|n| files::map_entry(&format!("GR-1-{n:02}")))
        .collect();
    content.write("topic-map.json", &json!({"topics": many}));
    let found = problems(&content).join("\n");
    assert!(
        found.contains("topics[20]: more than 20 topics in level 1"),
        "{found}"
    );

    let content = Content::standard(&["GR-1-01"]);
    content.write("topics/GR-1-05.json", &files::lesson("GR-1-05"));
    let found = problems(&content).join("\n");
    assert!(
        found.contains("topics/GR-1-05.json:")
            && found.contains("code: GR-1-05 is not in topic-map.json"),
        "{found}"
    );

    let content = Content::standard(&["GR-1-01"]);
    content.write("topics/copy.json", &files::lesson("GR-1-01"));
    let found = problems(&content);
    assert!(
        found.iter().any(|l| l.starts_with("topics/GR-1-01.json:")
            && l.contains("is also the code of topics/copy.json")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|l| l.starts_with("topics/copy.json:")
            && l.contains("is also the code of topics/GR-1-01.json")),
        "{found:?}"
    );
}

#[test]
fn f08_r02_review_record_must_belong_to_a_lesson() {
    let content = Content::standard(&["GR-1-01"]);
    content.write("reviews/GR-1-01-v1.json", &json!({"rubric": "ok"}));
    assert!(problems(&content).is_empty());
    content.write("reviews/GR-1-01-v2.json", &json!({"rubric": "ok"}));
    let found = problems(&content);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].starts_with("reviews/GR-1-01-v2.json:1:")
            && found[0].contains("no lesson file for GR-1-01 version 2"),
        "{found:?}"
    );
    std::fs::remove_file(content.path().join("reviews/GR-1-01-v2.json")).unwrap();
    content.write("reviews/GR-1-01-v1.json", &json!([1]));
    let found = problems(&content);
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("record: must be an object"), "{found:?}");
    content.write(
        "reviews/GR-1-01-v1.json",
        &json!({"text": "x".repeat(33_000)}),
    );
    let found = problems(&content);
    assert!(
        found[0].contains("record: is larger than 32 KiB"),
        "{found:?}"
    );
}

#[test]
fn f08_r02_oversized_input_is_refused() {
    let content = Content::standard(&["GR-1-01"]);
    content.write_text("topics/GR-1-01.json", &" ".repeat(1024 * 1024 + 1));
    let found = problems(&content);
    assert_eq!(
        found,
        ["topics/GR-1-01.json:1: (file): is larger than 1 MiB"]
    );

    let content = Content::standard(&["GR-1-01"]);
    for n in 0..200 {
        content.write_text(&format!("topics/extra-{n:03}.json"), "{}");
    }
    let found = problems(&content);
    assert_eq!(found, ["topics:1: (file): more than 200 files"]);

    let content = Content::standard(&["GR-1-01"]);
    let many: Vec<Value> = (1..=81)
        .map(|n| files::map_entry(&format!("GR-{}-{:02}", 1 + (n - 1) / 20, 1 + (n - 1) % 20)))
        .collect();
    content.write("topic-map.json", &json!({"topics": many}));
    let found = problems(&content);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].ends_with("topics: more than 80 topics"),
        "{found:?}"
    );
}

#[test]
fn f08_r08_stored_text_of_reorder_and_combine() {
    let content = Content::standard(&["GR-1-01"]);
    let found = folder(&content);
    let lesson = &found.lessons[0];
    let reorder = lesson
        .exercises
        .iter()
        .find(|e| e.kind == ExerciseKind::Reorder)
        .unwrap();
    assert_eq!(reorder.content["text"], Value::Null);
    let combine = lesson
        .exercises
        .iter()
        .find(|e| e.kind == ExerciseKind::Combine)
        .unwrap();
    assert_eq!(
        combine.content["text"],
        json!("I was tired.\nI went to bed.")
    );
    let fill = lesson
        .exercises
        .iter()
        .find(|e| e.kind == ExerciseKind::FillBlank)
        .unwrap();
    assert_eq!(fill.content["text"], json!("He ___ a book."));
    assert!(fill.content.get("kind").is_none() && fill.content.get("error_code").is_none());
    assert_eq!(lesson.content.as_object().unwrap().len(), 6);
}

#[test]
fn f08_r02_load_stores_the_map_lessons_and_exercises_once() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let db = Db::new().await;
        let content = Content::standard(&["GR-1-01", "GR-1-02"]);
        let found = folder(&content);
        let first = loader::load(&db.pool, &found, OffsetDateTime::now_utc(), &UuidV7Generator).await.unwrap();
        assert_eq!(
            first.lines(),
            ["topics 2", "lessons new 2 unchanged 0 checked 0", "exercises new 24 unchanged 0"]
        );
        let mut conn = db.pool.acquire().await.unwrap();
        let map = topic_map(&mut conn, Uuid::now_v7()).await.unwrap();
        assert_eq!(map.iter().map(|t| t.code.as_str()).collect::<Vec<_>>(), ["GR-1-01", "GR-1-02"]);
        assert!(map.iter().all(|t| !t.available));
        assert_eq!(map[1].position, 2);
        drop(conn);
        let second = loader::load(&db.pool, &found, OffsetDateTime::now_utc(), &UuidV7Generator).await.unwrap();
        assert_eq!(
            second.lines(),
            ["topics 2", "lessons new 0 unchanged 2 checked 0", "exercises new 0 unchanged 24"]
        );
        assert_eq!(db.count("SELECT count(*) FROM grammar_exercises").await, 24);
        assert_eq!(db.count("SELECT count(*) FROM grammar_lessons").await, 2);
        assert_eq!(
            db.count("SELECT count(*) FROM grammar_exercises WHERE state = 'active' AND origin = 'ai_checked' AND lesson_version = 1").await,
            24
        );
        assert_eq!(db.count("SELECT count(*) FROM grammar_exercises WHERE source_ref = 'GR-1-01-E01'").await, 1);
    });
}

#[tokio::test]
async fn f08_r02_reordering_the_map_does_not_hit_the_position_key() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    loader::load(
        &db.pool,
        &folder(&content),
        OffsetDateTime::now_utc(),
        &UuidV7Generator,
    )
    .await
    .unwrap();
    content.write("topic-map.json", &json!({"topics": [files::map_entry("GR-1-01"), files::map_entry("GR-1-02"), files::map_entry("GR-1-03")]}));
    content.write("topics/GR-1-03.json", &files::lesson("GR-1-03"));
    let summary = loader::load(
        &db.pool,
        &folder(&content),
        OffsetDateTime::now_utc(),
        &UuidV7Generator,
    )
    .await
    .unwrap();
    assert_eq!(summary.topics, 3);
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_topics WHERE position > 0")
            .await,
        3
    );
}

#[tokio::test]
async fn f08_r02_a_folder_with_a_problem_stores_nothing() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    content.edit("topics/GR-1-02.json", |v| {
        v["sources"][0]["url"] = json!("ftp://x")
    });
    assert!(loader::check_folder(content.path()).is_err());
    assert_eq!(db.count("SELECT count(*) FROM grammar_lessons").await, 0);
    assert_eq!(db.count("SELECT count(*) FROM grammar_topics").await, 0);
}

#[tokio::test]
async fn f08_r12_a_review_record_makes_the_lesson_checked() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    let now = OffsetDateTime::now_utc();
    loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_lessons WHERE state = 'draft'")
            .await,
        2
    );
    content.write("reviews/GR-1-01-v1.json", &json!({"rubric": "test"}));
    let summary = loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    assert_eq!(summary.lessons_checked, 1);
    assert_eq!(db.count("SELECT count(*) FROM grammar_lessons WHERE state = 'checked' AND review_record = '{\"rubric\": \"test\"}'::jsonb").await, 1);
    loader::publish(&db.pool, "b1", &["GR-1-01".to_owned()], now)
        .await
        .unwrap();
    content.write("reviews/GR-1-02-v1.json", &json!({"rubric": "late"}));
    loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    // a record that arrives with the lesson already stored as published changes nothing
    content.write("reviews/GR-1-01-v1.json", &json!({"rubric": "changed"}));
    let summary = loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    assert_eq!(summary.lessons_checked, 0);
    assert_eq!(db.count("SELECT count(*) FROM grammar_lessons WHERE review_record = '{\"rubric\": \"test\"}'::jsonb").await, 1);
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_lessons WHERE state = 'published'")
            .await,
        1
    );
}

#[tokio::test]
async fn f08_r12_publish_opens_only_checked_lessons() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    let now = OffsetDateTime::now_utc();
    loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    let both = ["GR-1-01".to_owned(), "GR-1-02".to_owned()];
    let refused = loader::publish(&db.pool, "b1", &both[..1], now)
        .await
        .unwrap_err();
    assert!(matches!(refused, LoadError::NotChecked(ref codes) if codes == &["GR-1-01"]));

    content.write("reviews/GR-1-01-v1.json", &json!({"rubric": "test"}));
    loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    let refused = loader::publish(&db.pool, "b1", &both, now)
        .await
        .unwrap_err();
    assert!(matches!(refused, LoadError::NotChecked(ref codes) if codes == &["GR-1-02"]));
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_lessons WHERE state = 'published'")
            .await,
        0
    );
    assert!(matches!(
        loader::publish(&db.pool, "", &both[..1], now).await,
        Err(LoadError::BadBatch)
    ));
    assert!(matches!(
        loader::publish(&db.pool, "b1", &["x".to_owned()], now).await,
        Err(LoadError::BadCode(_))
    ));

    let done = loader::publish(&db.pool, "b1", &both[..1], now)
        .await
        .unwrap();
    assert_eq!(done, 1);
    let mut conn = db.pool.acquire().await.unwrap();
    let map = topic_map(&mut conn, Uuid::now_v7()).await.unwrap();
    assert!(map[0].available && !map[1].available);
    let lesson = published_lesson(&mut conn, "GR-1-01")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((lesson.version, lesson.batch.as_deref()), (1, Some("b1")));
    let overview = lesson_overview(&mut conn).await.unwrap();
    assert_eq!(overview[0].state, LessonState::Published);
    assert_eq!(overview[0].exercise_count, 12);
    drop(conn);
    let lines = loader::status(&db.pool).await.unwrap();
    assert_eq!(
        lines,
        [
            "GR-1-01 v1 published exercises=12 batch=b1",
            "GR-1-02 v1 draft exercises=12"
        ]
    );
}

#[tokio::test]
async fn f08_r12_version_2_replaces_version_1_with_its_own_exercises() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01"]);
    let now = OffsetDateTime::now_utc();
    content.write("reviews/GR-1-01-v1.json", &json!({"rubric": "v1"}));
    loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    loader::publish(&db.pool, "b1", &["GR-1-01".to_owned()], now)
        .await
        .unwrap();

    let mut kinds = KINDS.to_vec();
    kinds.push("rewrite");
    std::fs::remove_file(content.path().join("reviews/GR-1-01-v1.json")).unwrap();
    content.edit("topics/GR-1-01.json", |v| {
        v["version"] = json!(2);
        let mut items = files::exercises("GR-1-01", &KINDS);
        let mut extra = files::exercise("GR-1-01", 13, "rewrite");
        extra["text"] = json!("A new sentence to rewrite.");
        items.as_array_mut().unwrap().push(extra);
        v["exercises"] = items;
    });
    content.write("reviews/GR-1-01-v2.json", &json!({"rubric": "v2"}));
    let summary = loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();
    assert_eq!(summary.exercises_new, 13);
    assert_eq!(db.count("SELECT count(*) FROM grammar_exercises").await, 25);
    loader::publish(&db.pool, "b2", &["GR-1-01".to_owned()], now)
        .await
        .unwrap();
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_lessons WHERE state = 'retired' AND version = 1")
            .await,
        1
    );
    let mut conn = db.pool.acquire().await.unwrap();
    let active = active_exercises(&mut conn, "GR-1-01", 200).await.unwrap();
    assert_eq!(active.len(), 13);
    assert!(active.iter().all(|e| e.source_ref.is_some()));
    let versions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grammar_exercises WHERE lesson_version = 2")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(versions, 13);
}

type Change = fn(&mut Value);

#[tokio::test]
async fn f08_r12_a_stored_version_is_never_changed_by_a_load() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01"]);
    let now = OffsetDateTime::now_utc();
    loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap();

    content.edit(LESSON, |v| v["exercises"][5]["accepted"][0] = json!("had"));
    let error = loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "GR-1-01 version 1 (exercise GR-1-01-E06) is already stored with other content: raise `version` in the file"
    );
    content.edit(LESSON, |v| {
        v["exercises"][5] = files::exercise("GR-1-01", 6, "fill_blank")
    });

    let outside_hash: [(&str, Change); 4] = [
        ("explanation", |e| {
            e["explanation"]["en"] = json!("Another explanation.")
        }),
        ("distractors", |e| e["distractors"] = json!(["other"])),
        ("instruction.vi", |e| e["instruction"]["vi"] = json!("Khac")),
        ("error_code", |e| e["error_code"] = json!("ART-01")),
    ];
    for (name, change) in outside_hash {
        let original = content.read(LESSON);
        content.edit(LESSON, |v| change(&mut v["exercises"][5]));
        let error = loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "GR-1-01 version 1 (exercise GR-1-01-E06) is already stored with other content: raise `version` in the file",
            "change in {name}"
        );
        content.write(LESSON, &original);
    }
    content.edit(LESSON, |v| v["rule"]["en"] = json!("A changed rule."));
    let error = loader::load(&db.pool, &folder(&content), now, &UuidV7Generator)
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "GR-1-01 version 1 is already stored with other content: raise `version` in the file"
    );
    let stored: Value = sqlx::query_scalar("SELECT content FROM grammar_lessons")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(stored["rule"]["en"], json!("A short rule."));
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_exercises WHERE content->'accepted'->>0 = 'had'")
            .await,
        0
    );
}

#[tokio::test]
async fn f08_r02_two_loads_at_once_store_one_set() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01", "GR-1-02"]);
    let found = folder(&content);
    let now = OffsetDateTime::now_utc();
    let (a, b) = tokio::join!(
        loader::load(&db.pool, &found, now, &UuidV7Generator),
        loader::load(&db.pool, &found, now, &UuidV7Generator)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.lessons_new + b.lessons_new, 2);
    assert_eq!(a.exercises_new + b.exercises_new, 24);
    assert_eq!(db.count("SELECT count(*) FROM grammar_exercises").await, 24);
    assert_eq!(db.count("SELECT count(*) FROM grammar_lessons").await, 2);
}

#[tokio::test]
async fn f08_r02_ai_exercises_stay_unique_among_themselves() {
    let db = Db::new().await;
    let content = Content::standard(&["GR-1-01"]);
    loader::load(
        &db.pool,
        &folder(&content),
        OffsetDateTime::now_utc(),
        &UuidV7Generator,
    )
    .await
    .unwrap();
    let pool = &db.pool;
    assert_eq!(put(pool, None, None).await, ExerciseInserted::Stored);
    assert_eq!(put(pool, None, None).await, ExerciseInserted::Duplicate);
    assert_eq!(
        put(pool, Some(1), Some("own")).await,
        ExerciseInserted::Stored
    );
    assert_eq!(
        put(pool, Some(1), Some("other")).await,
        ExerciseInserted::Duplicate
    );
}

async fn put(
    pool: &sqlx::PgPool,
    version: Option<i32>,
    source_ref: Option<&str>,
) -> ExerciseInserted {
    let hash = "ab".repeat(32);
    let body = json!({"text": "x"});
    let mut conn = pool.acquire().await.unwrap();
    insert_exercise(
        &mut conn,
        &NewExercise {
            exercise_id: Uuid::now_v7(),
            topic_code: "GR-1-01",
            lesson_version: version,
            source_ref,
            kind: ExerciseKind::FillBlank,
            origin: Origin::AiGenerated,
            state: ExerciseState::Active,
            error_code: "ART-01",
            content: &body,
            content_hash: &hash,
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .unwrap()
}
