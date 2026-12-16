#![cfg(test)]

mod support;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Once;

use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, op_id};
use tracing_subscriber::layer::{Context, SubscriberExt};
use uuid::Uuid;

fn path_of_test(id: Uuid) -> String {
    format!("/api/v1/tests/{id}")
}

async fn read(api: &Api, caller: Caller, path: &str) -> Reply {
    api.send(api.as_user(get(path), caller)).await
}

async fn complete_test(api: &Api, owner: Caller, title: &str, spec: &TreeSpec) -> Uuid {
    api.seed_complete(owner.user_id, &SeedTest::new(title, spec))
        .await
        .test_id
}

fn titles(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn f01_r19_user_b_gets_404_for_a_private_test_and_set_of_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let set = api.seed_set(a.user_id, "Book").await;
    let spec = TreeSpec::default();
    let mut seed = SeedTest::new("Private test", &spec);
    seed.test_set_id = Some(set);
    seed.number = Some(1);
    let test = api.seed_complete(a.user_id, &seed).await.test_id;
    let own_test = read(&api, a, &path_of_test(test)).await;
    assert_eq!(own_test.status, 200, "{}", own_test.text());
    let own_set = read(&api, a, &format!("/api/v1/test-sets/{set}")).await;
    assert_eq!(own_set.status, 200, "{}", own_set.text());
    assert_eq!(own_set.json()["test_count"], 1);
    assert_eq!(own_set.json()["tests"][0]["id"], json!(test));

    for (name, id, unknown) in [
        ("getTest", path_of_test(test), path_of_test(Uuid::now_v7())),
        (
            "getTestSet",
            format!("/api/v1/test-sets/{set}"),
            format!("/api/v1/test-sets/{}", Uuid::now_v7()),
        ),
    ] {
        let theirs = read(&api, b, &id).await;
        let missing = read(&api, b, &unknown).await;
        assert_eq!(theirs.status, 404, "{name}: {}", theirs.text());
        assert_eq!(theirs.without_trace(), missing.without_trace(), "{name}");
        assert_eq!(
            theirs.header("content-type").as_deref(),
            Some("application/problem+json")
        );
    }
    for list in [
        "/api/v1/tests",
        "/api/v1/test-sets",
        "/api/v1/tests?q=Private",
    ] {
        let reply = read(&api, b, list).await;
        assert_eq!(reply.status, 200);
        assert_eq!(
            reply.json(),
            json!({"items": [], "next_cursor": null, "has_more": false}),
            "{list}"
        );
    }
    assert_eq!(
        read(&api, a, &path_of_test(test)).await.json(),
        own_test.json()
    );
    assert_eq!(
        read(&api, a, &format!("/api/v1/test-sets/{set}"))
            .await
            .json(),
        own_set.json()
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM tests WHERE state = 'complete'")
            .await,
        1
    );
    let listed = read(&api, a, "/api/v1/tests").await.json();
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn f01_r19_user_b_cannot_read_edit_undo_or_complete_a_draft_of_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let import = api.import_in_preview(a).await;
    let spec = TreeSpec {
        both: vec![5],
        ..TreeSpec::default()
    };
    let mut seed = SeedTest::new("Draft", &spec);
    seed.import_id = Some(import);
    let seeded = api.seed_draft(a.user_id, &seed).await;
    let unknown = Uuid::now_v7();
    let state = |api: &Api| {
        let pool = api.db.pool.clone();
        let version = seeded.version_id;
        let test = seeded.test_id;
        async move {
            let revision: i32 =
                sqlx::query_scalar("SELECT revision FROM section_versions WHERE id = $1")
                    .bind(version)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            let answers: i64 = sqlx::query_scalar("SELECT count(*) FROM answers")
                .fetch_one(&pool)
                .await
                .unwrap();
            let journal: i64 = sqlx::query_scalar("SELECT count(*) FROM section_edit_log")
                .fetch_one(&pool)
                .await
                .unwrap();
            let test_state: String = sqlx::query_scalar("SELECT state FROM tests WHERE id = $1")
                .bind(test)
                .fetch_one(&pool)
                .await
                .unwrap();
            let events: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM outbox_events WHERE subject = 'content.test.completed.v1'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            (revision, answers, journal, test_state, events)
        }
    };
    let before = state(&api).await;
    let ops =
        json!([{"op": "set_answer", "op_id": op_id(), "question": 5, "accepted": ["stolen"]}]);

    let mut results: Vec<(&str, Reply, Reply)> = Vec::new();
    let theirs = api.section_get(b, import, "listening").await;
    let missing = api.section_get(b, unknown, "listening").await;
    results.push(("get", theirs, missing));
    let theirs = api
        .section_patch(b, import, "listening", Some("W/\"1\""), &ops)
        .await;
    let missing = api
        .section_patch(b, unknown, "listening", Some("W/\"1\""), &ops)
        .await;
    results.push(("patch", theirs, missing));
    let theirs = api.section_undo(b, import, "listening").await;
    let missing = api.section_undo(b, unknown, "listening").await;
    results.push(("undo", theirs, missing));
    for confirm in [true, false] {
        let theirs = api
            .complete_import(b, import, confirm, Uuid::now_v7())
            .await;
        let missing = api
            .complete_import(b, unknown, confirm, Uuid::now_v7())
            .await;
        results.push(("complete", theirs, missing));
    }
    let garbage = api
        .post_json(
            b,
            &format!("/api/v1/imports/{import}/complete"),
            &json!({"nope": 1}),
        )
        .await;
    let garbage_missing = api
        .post_json(
            b,
            &format!("/api/v1/imports/{unknown}/complete"),
            &json!({"nope": 1}),
        )
        .await;
    results.push(("complete with a bad body", garbage, garbage_missing));
    for (name, theirs, missing) in results {
        assert_eq!(theirs.status, 404, "{name}: {}", theirs.text());
        assert_eq!(theirs.without_trace(), missing.without_trace(), "{name}");
    }
    assert_eq!(state(&api).await, before);
    let owner_view = api.section_get(a, import, "listening").await;
    assert_eq!(owner_view.status, 200);
    assert_eq!(
        support::question_of(&owner_view.json(), 5)["answers"]["user"],
        Value::Null
    );
}

#[tokio::test]
async fn f01_r19_user_b_gets_no_link_for_audio_or_page_of_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let import = api.import_in_preview(a).await;
    let spec = TreeSpec::default();
    let seeded = api
        .seed_complete(a.user_id, &SeedTest::new("Mine", &spec))
        .await;
    let audio_of_a = seeded.audio[0];
    let pdf_of_a: Uuid =
        sqlx::query_scalar("SELECT file_id FROM import_files WHERE import_id = $1")
            .bind(import)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    let page_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO import_pages (id, import_id, file_id, pdf_page, storage_key, created_at) \
         VALUES ($1, $2, $3, 1, $4, $5)",
    )
    .bind(page_id)
    .bind(import)
    .bind(pdf_of_a)
    .bind(format!("pages/{}/{page_id}.png", a.user_id))
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    let audio_of_b = api.db.insert_audio_file(b.user_id, "b.wav").await;
    let links = |caller: Caller, items: Value| {
        let api = &api;
        async move {
            api.post_json(caller, "/api/v1/media/links", &json!({"items": items}))
                .await
        }
    };

    let random_audio = links(b, json!([{"type": "audio", "id": Uuid::now_v7()}])).await;
    let random_page = links(b, json!([{"type": "page", "id": Uuid::now_v7()}])).await;
    let foreign_audio = links(b, json!([{"type": "audio", "id": audio_of_a}])).await;
    let foreign_page = links(b, json!([{"type": "page", "id": page_id}])).await;
    assert_eq!(foreign_audio.status, 404, "{}", foreign_audio.text());
    assert_eq!(foreign_audio.without_trace(), random_audio.without_trace());
    assert_eq!(foreign_page.status, 404, "{}", foreign_page.text());
    assert_eq!(foreign_page.without_trace(), random_page.without_trace());
    let mixed = links(
        b,
        json!([{"type": "audio", "id": audio_of_b}, {"type": "audio", "id": audio_of_a}]),
    )
    .await;
    assert_eq!(mixed.status, 404);
    assert!(!mixed.text().contains("\"url\""), "no link is made");

    let own = links(
        a,
        json!([{"type": "audio", "id": audio_of_a}, {"type": "page", "id": page_id}]),
    )
    .await;
    assert_eq!(own.status, 200, "{}", own.text());
    assert_eq!(own.json()["items"].as_array().unwrap().len(), 2);
    sqlx::query("UPDATE files SET deleted_at = $2 WHERE id = $1")
        .bind(audio_of_b)
        .bind(api.now())
        .execute(&api.db.pool)
        .await
        .unwrap();
    let deleted = links(b, json!([{"type": "audio", "id": audio_of_b}])).await;
    assert_eq!(deleted.status, 404, "a deleted file has no link");
    sqlx::query("UPDATE imports SET deleted_at = $2 WHERE id = $1")
        .bind(import)
        .bind(api.now())
        .execute(&api.db.pool)
        .await
        .unwrap();
    let dropped = links(a, json!([{"type": "page", "id": page_id}])).await;
    assert_eq!(
        dropped.status, 404,
        "a page of a deleted import has no link"
    );
}

#[tokio::test]
async fn f01_r19_a_deleted_or_draft_or_withdrawn_test_is_hidden_or_gone() {
    let api = Api::with_memory().await;
    let a = Caller::new();
    let set = api.seed_set(a.user_id, "Book").await;
    let spec = TreeSpec::default();
    let seed_in = |title: &'static str, number: i32| {
        let spec = &spec;
        let mut seed = SeedTest::new(title, spec);
        seed.test_set_id = Some(set);
        seed.number = Some(number);
        seed
    };
    let visible = api
        .seed_complete(a.user_id, &seed_in("Visible", 1))
        .await
        .test_id;
    let deleted = api
        .seed_complete(a.user_id, &seed_in("Deleted", 2))
        .await
        .test_id;
    let withdrawn = api
        .seed_complete(a.user_id, &seed_in("Withdrawn", 3))
        .await
        .test_id;
    let draft = api
        .seed_draft(a.user_id, &seed_in("Draft", 4))
        .await
        .test_id;
    sqlx::query("UPDATE tests SET deleted_at = $2 WHERE id = $1")
        .bind(deleted)
        .bind(api.now())
        .execute(&api.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tests SET withdrawn_at = $2 WHERE id = $1")
        .bind(withdrawn)
        .bind(api.now())
        .execute(&api.db.pool)
        .await
        .unwrap();

    assert_eq!(read(&api, a, &path_of_test(visible)).await.status, 200);
    for (name, id) in [("deleted", deleted), ("draft", draft)] {
        let reply = read(&api, a, &path_of_test(id)).await;
        assert_eq!(reply.status, 404, "{name}");
        assert_eq!(reply.code(), "NOT_FOUND");
    }
    let gone = read(&api, a, &path_of_test(withdrawn)).await;
    assert_eq!(gone.status, 410, "{}", gone.text());
    assert_eq!(gone.code(), "WITHDRAWN");

    let listed = read(&api, a, "/api/v1/tests").await.json();
    assert_eq!(titles(&listed), ["Visible"]);
    let sets = read(&api, a, "/api/v1/test-sets").await.json();
    assert_eq!(sets["items"].as_array().unwrap().len(), 1);
    assert_eq!(sets["items"][0]["test_count"], 1);
    let one = read(&api, a, &format!("/api/v1/test-sets/{set}"))
        .await
        .json();
    assert_eq!(one["test_count"], 1);
    assert_eq!(one["tests"].as_array().unwrap().len(), 1);

    let only_draft = api.seed_set(a.user_id, "Only a draft").await;
    let mut seed = SeedTest::new("Lonely draft", &spec);
    seed.test_set_id = Some(only_draft);
    seed.number = Some(1);
    api.seed_draft(a.user_id, &seed).await;
    let sets = read(&api, a, "/api/v1/test-sets").await.json();
    assert_eq!(
        sets["items"].as_array().unwrap().len(),
        1,
        "a book with no finished test is not listed"
    );
    let hidden = read(&api, a, &format!("/api/v1/test-sets/{only_draft}")).await;
    assert_eq!(hidden.status, 404);
}

thread_local! {
    static STATEMENTS: Cell<usize> = const { Cell::new(0) };
}

/// Counts the statements sqlx logs on the thread that runs them.
struct Counter;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Counter {
    fn on_event(&self, event: &tracing::Event<'_>, _context: Context<'_, S>) {
        if event.metadata().target() == "sqlx::query" {
            STATEMENTS.with(|count| count.set(count.get() + 1));
        }
    }
}

static INSTALL: Once = Once::new();

/// How many statements one call sends to the database. The test runtime has one thread, so
/// the thread-local count sees every statement of the call. The subscriber is installed once
/// for the whole process: swapping subscribers while other tests run loses events.
async fn statements(api: &Api, caller: Caller, path: &str) -> (usize, Reply) {
    INSTALL.call_once(|| {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(Counter))
            .expect("no other subscriber in this test binary");
    });
    let before = STATEMENTS.with(Cell::get);
    let reply = read(api, caller, path).await;
    (STATEMENTS.with(Cell::get) - before, reply)
}

#[tokio::test]
async fn f01_r01_list_tests_filters_and_pages_without_a_query_per_test() {
    let api = Api::with_memory().await;
    let a = Caller::new();
    let sources = ["user_upload", "practice", "official"];
    let mut ids = Vec::new();
    for n in 0..25usize {
        let title = match n {
            3 => "Rate 100% sure".to_owned(),
            4 => "Under_score".to_owned(),
            _ => format!("Cambridge {n:02}"),
        };
        let spec = TreeSpec {
            question_type: if n % 5 == 0 {
                "matching"
            } else {
                "form_completion"
            },
            ..TreeSpec::default()
        };
        let mut seed = SeedTest::new(&title, &spec);
        seed.source_kind = sources[n % 3];
        let id = api.seed_complete(a.user_id, &seed).await.test_id;
        if n % 4 == 0 {
            sqlx::query("UPDATE tests SET trust = 'recalled' WHERE id = $1")
                .bind(id)
                .execute(&api.db.pool)
                .await
                .unwrap();
        }
        ids.push(id);
    }
    let (many, reply) = statements(&api, a, "/api/v1/tests?limit=20").await;
    assert_eq!(reply.json()["items"].as_array().unwrap().len(), 20);
    assert!(many > 0, "the counter sees the statements");

    // Pages of 10 walk every test once, newest first.
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut path = "/api/v1/tests?limit=10".to_owned();
        if let Some(cursor) = &cursor {
            path.push_str(&format!("&cursor={cursor}"));
        }
        let page = read(&api, a, &path).await.json();
        pages += 1;
        for item in page["items"].as_array().unwrap() {
            seen.push(item["id"].as_str().unwrap().to_owned());
        }
        assert_eq!(page["has_more"], page["next_cursor"].is_string());
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    let expected: Vec<String> = ids.iter().rev().map(Uuid::to_string).collect();
    assert_eq!(seen, expected);
    assert_eq!(seen.iter().collect::<BTreeSet<_>>().len(), 25);

    let count = |path: &'static str| {
        let api = &api;
        async move {
            let reply = read(api, a, path).await;
            assert_eq!(reply.status, 200, "{path}: {}", reply.text());
            reply.json()["items"].as_array().unwrap().len()
        }
    };
    assert_eq!(count("/api/v1/tests?limit=100&skill=listening").await, 25);
    assert_eq!(count("/api/v1/tests?limit=100&skill=reading").await, 0);
    assert_eq!(count("/api/v1/tests?limit=100&source=practice").await, 8);
    assert_eq!(count("/api/v1/tests?limit=100&source=official").await, 8);
    assert_eq!(count("/api/v1/tests?limit=100&source=nothing").await, 0);
    assert_eq!(count("/api/v1/tests?limit=100&trust=recalled").await, 7);
    assert_eq!(count("/api/v1/tests?limit=100&trust=unverified").await, 18);
    assert_eq!(
        count("/api/v1/tests?limit=100&question_type=matching").await,
        5
    );
    assert_eq!(
        count("/api/v1/tests?limit=100&question_type=map_labelling").await,
        0
    );
    assert_eq!(
        count("/api/v1/tests?limit=100&topic=travel_tourism").await,
        0
    );
    assert_eq!(count("/api/v1/tests?limit=100&q=cambridge").await, 23);
    assert_eq!(
        count("/api/v1/tests?limit=100&q=%25").await,
        1,
        "% is plain text"
    );
    assert_eq!(
        count("/api/v1/tests?limit=100&q=_").await,
        1,
        "_ is plain text"
    );
    assert_eq!(
        count("/api/v1/tests?limit=100&q=%5C").await,
        0,
        "a backslash is plain text"
    );
    assert_eq!(
        count("/api/v1/tests?limit=100&source=official&trust=recalled&question_type=matching")
            .await,
        1
    );

    for (path, status) in [
        ("/api/v1/tests?skill=dancing", 422),
        ("/api/v1/tests?limit=0", 400),
        ("/api/v1/tests?limit=101", 400),
        ("/api/v1/tests?limit=abc", 400),
        ("/api/v1/tests?cursor=garbage", 400),
        ("/api/v1/tests?cursor=MTIz", 400),
        ("/api/v1/test-sets?cursor=garbage", 400),
    ] {
        assert_eq!(read(&api, a, path).await.status, status, "{path}");
    }
    let long = "x".repeat(101);
    assert_eq!(
        read(&api, a, &format!("/api/v1/tests?q={long}"))
            .await
            .status,
        422
    );
    let fine = "x".repeat(100);
    assert_eq!(
        read(&api, a, &format!("/api/v1/tests?q={fine}"))
            .await
            .status,
        200
    );

    let (small, _) = statements(&api, a, "/api/v1/tests?limit=1").await;
    assert_eq!(small, many, "a page of 1 and a page of 20 cost the same");
}

#[tokio::test]
async fn f01_r01_statements_of_a_page_do_not_grow_with_the_number_of_tests() {
    let api = Api::with_memory().await;
    let a = Caller::new();
    let spec = TreeSpec::default();
    for n in 0..5 {
        complete_test(&api, a, &format!("Test {n}"), &spec).await;
    }
    let (few, reply) = statements(&api, a, "/api/v1/tests?limit=20").await;
    assert_eq!(reply.json()["items"].as_array().unwrap().len(), 5);
    for n in 5..25 {
        complete_test(&api, a, &format!("Test {n}"), &spec).await;
    }
    let (many, reply) = statements(&api, a, "/api/v1/tests?limit=20").await;
    assert_eq!(reply.json()["items"].as_array().unwrap().len(), 20);
    assert!(few > 0 && few <= 3, "{few} statements");
    assert_eq!(few, many);
    let (sets_few, _) = statements(&api, a, "/api/v1/test-sets").await;
    assert!(sets_few <= 2, "{sets_few} statements");
}

#[tokio::test]
async fn f01_r05_labels_and_exam_rule_follow_the_section() {
    let api = Api::with_memory().await;
    let a = Caller::new();
    struct Case {
        title: &'static str,
        spec: TreeSpec,
        labels: Value,
        complete: bool,
        exam_allowed: bool,
        reasons: Value,
    }
    let base = TreeSpec::default;
    let cases = vec![
        Case {
            title: "full",
            spec: base(),
            labels: json!(["private"]),
            complete: true,
            exam_allowed: true,
            reasons: json!([]),
        },
        Case {
            title: "missing 37",
            spec: TreeSpec {
                missing: vec![37],
                ..base()
            },
            labels: json!(["private", "incomplete"]),
            complete: false,
            exam_allowed: false,
            reasons: json!(["MISSING_QUESTIONS"]),
        },
        Case {
            title: "missing answer",
            spec: TreeSpec {
                unanswered: vec![3],
                ..base()
            },
            labels: json!(["private"]),
            complete: true,
            exam_allowed: false,
            reasons: json!(["MISSING_ANSWERS"]),
        },
        Case {
            title: "part 2 without audio",
            spec: TreeSpec {
                audio_parts: vec![1, 3, 4],
                ..base()
            },
            labels: json!(["private"]),
            complete: true,
            exam_allowed: false,
            reasons: json!(["MISSING_AUDIO"]),
        },
        Case {
            title: "ai only",
            spec: TreeSpec {
                ai_only: vec![7],
                ..base()
            },
            labels: json!(["private", "ai_answers"]),
            complete: true,
            exam_allowed: true,
            reasons: json!([]),
        },
        Case {
            title: "flagged",
            spec: TreeSpec {
                flagged: vec![8],
                both: vec![9],
                ..base()
            },
            labels: json!(["private", "needs_check"]),
            complete: true,
            exam_allowed: true,
            reasons: json!([]),
        },
    ];
    for case in cases {
        let id = complete_test(&api, a, case.title, &case.spec).await;
        let reply = read(&api, a, &path_of_test(id)).await;
        assert_eq!(reply.status, 200, "{}: {}", case.title, reply.text());
        let body = reply.json();
        assert_eq!(body["labels"], case.labels, "{}", case.title);
        assert_eq!(body["visibility"], "private");
        let section_id: Uuid = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
            .bind(id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
        let mut sections = body["sections"].clone();
        for section in sections.as_array_mut().unwrap() {
            let map = section.as_object_mut().unwrap();
            assert_eq!(map.remove("parts").unwrap().as_array().unwrap().len(), 4);
            assert_eq!(map.remove("groups").unwrap().as_array().unwrap().len(), 4);
        }
        assert_eq!(
            sections,
            json!([{
                "id": section_id,
                "skill": "listening",
                "complete": case.complete,
                "exam_allowed": case.exam_allowed,
                "reasons": case.reasons,
            }]),
            "{}",
            case.title
        );
    }
    let page = read(&api, a, "/api/v1/tests?limit=100").await.json();
    let by_title = |title: &str| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["title"] == title)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        by_title("missing 37")["labels"],
        json!(["private", "incomplete"])
    );
    assert_eq!(
        by_title("ai only")["labels"],
        json!(["private", "ai_answers"])
    );
    assert_eq!(by_title("flagged")["skills"], json!(["listening"]));
    assert_eq!(by_title("flagged")["source"], "user_upload");
    assert_eq!(by_title("flagged")["trust"], "unverified");
}
