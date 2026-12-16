#![cfg(test)]

use crate::support;

use content::domain::tree::Skill;
use content::store::tree::save_section_draft;
use serde_json::{Value, json};
use support::{Api, Caller, SeedTest, TreeSpec, get, listening_content, op_id};
use uuid::Uuid;

const COMPLETED: &str = "content.test.completed.v1";

async fn draft_import(api: &Api, owner: Caller, spec: &TreeSpec) -> (Uuid, Uuid, Uuid) {
    let import = api.import_in_preview(owner).await;
    let mut seed = SeedTest::new("Draft", spec);
    seed.import_id = Some(import);
    let seeded = api.seed_draft(owner.user_id, &seed).await;
    (import, seeded.test_id, seeded.version_id)
}

async fn get_test(api: &Api, owner: Caller, id: Uuid) -> support::Reply {
    api.send(api.as_user(get(&format!("/api/v1/tests/{id}")), owner))
        .await
}

async fn test_state(api: &Api, id: Uuid) -> String {
    sqlx::query_scalar("SELECT state FROM tests WHERE id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn version_state(api: &Api, id: Uuid) -> (String, bool) {
    sqlx::query_as("SELECT state, locked_at IS NOT NULL FROM section_versions WHERE id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn import_row(api: &Api, id: Uuid) -> (String, i32) {
    sqlx::query_as("SELECT state, revision FROM imports WHERE id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f01_r05_complete_with_missing_question_37_is_incomplete_and_private() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (import, test_id, version_id) = draft_import(
        &api,
        owner,
        &TreeSpec {
            missing: vec![37],
            ..TreeSpec::default()
        },
    )
    .await;
    let before = import_row(&api, import).await;

    let refused = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(refused.status, 422, "{}", refused.text());
    assert_eq!(refused.code(), "WARNINGS_NOT_CONFIRMED");
    assert_eq!(test_state(&api, test_id).await, "draft");
    assert_eq!(
        version_state(&api, version_id).await,
        ("draft".to_owned(), false)
    );
    assert_eq!(import_row(&api, import).await, before);
    assert!(api.events(COMPLETED).await.is_empty());
    assert_eq!(
        get_test(&api, owner, test_id).await.status,
        404,
        "a draft is not in the library"
    );

    let done = api
        .complete_import(owner, import, true, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(done.json(), json!({"test_ids": [test_id]}));
    assert_eq!(test_state(&api, test_id).await, "complete");
    assert_eq!(
        version_state(&api, version_id).await,
        ("complete".to_owned(), true)
    );
    assert_eq!(import_row(&api, import).await.0, "completed");

    let test = get_test(&api, owner, test_id).await;
    assert_eq!(test.status, 200, "{}", test.text());
    let body = test.json();
    assert_eq!(
        body["labels"],
        json!(["private", "incomplete", "classifying"]),
        "the Listening test waits for its classification"
    );
    assert_eq!(body["classification"], "pending");
    assert_eq!(body["visibility"], "private");
    assert_eq!(body["source"], "user_upload");
    assert_eq!(body["trust"], "unverified");
    let section_id: Uuid = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let mut sections = body["sections"].clone();
    for section in sections.as_array_mut().unwrap() {
        let map = section.as_object_mut().unwrap();
        map.remove("parts");
        map.remove("groups");
    }
    assert_eq!(
        sections,
        json!([{
            "id": section_id,
            "skill": "listening",
            "complete": false,
            "exam_allowed": false,
            "reasons": ["MISSING_QUESTIONS"],
        }])
    );
    assert_eq!(api.events(COMPLETED).await.len(), 1);
}

/// Every string of `value`, at any depth.
fn leaf_strings(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) => vec![text.as_str()],
        Value::Array(items) => items.iter().flat_map(leaf_strings).collect(),
        Value::Object(fields) => fields.values().flat_map(leaf_strings).collect(),
        _ => Vec::new(),
    }
}

/// No answer (`a<n>`) or prompt (`Question <n>`) of the seeded tree is a value of the payload.
/// Values are compared whole: ids are hex and may contain `a1` by chance.
fn assert_no_tree_text(payload: &Value) {
    for text in leaf_strings(payload) {
        let is_answer = (1..=40).any(|n| text == format!("a{n}"));
        assert!(
            !is_answer && !text.contains("Question"),
            "tree text in the event: {text}"
        );
    }
}

#[test]
fn f01_r11_ids_that_contain_answer_like_hex_are_not_tree_text() {
    let id = Uuid::parse_str("019abca1-0000-7000-8000-0000000000a1").unwrap();
    assert_no_tree_text(&json!({"test_id": id, "skills": ["listening"]}));
    let leaked = std::panic::catch_unwind(|| assert_no_tree_text(&json!({"x": ["a37"]})));
    assert!(leaked.is_err(), "an answer value is found");
    let prompt = std::panic::catch_unwind(|| assert_no_tree_text(&json!({"p": "Question 4"})));
    assert!(prompt.is_err(), "a prompt value is found");
}

#[tokio::test]
async fn f01_r11_complete_emits_one_event_exactly_once() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (import, test_id, version_id) = draft_import(&api, owner, &TreeSpec::default()).await;
    let key = Uuid::now_v7();

    let first = api.complete_import(owner, import, false, key).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let replay = api.complete_import(owner, import, false, key).await;
    assert_eq!(replay.status, 200);
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    let later = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(later.status, 200, "{}", later.text());
    assert_eq!(later.json(), first.json());
    assert_eq!(first.json(), json!({"test_ids": [test_id]}));

    let events = api.events(COMPLETED).await;
    assert_eq!(events.len(), 1, "exactly one event");
    assert_eq!(
        events[0],
        json!({
            "test_id": test_id,
            "version_id": version_id,
            "skills": ["listening"],
            "source_label": "user_upload",
            "visibility": "private",
        })
    );
    let user: Option<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM outbox_events WHERE subject = $1")
            .bind(COMPLETED)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(user, Some(owner.user_id));
    assert_no_tree_text(&events[0]);
    assert_eq!(
        get_test(&api, owner, test_id).await.json()["labels"],
        json!(["private", "classifying"])
    );
}

#[tokio::test]
async fn f01_r11_contribute_is_not_available_yet() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (import, test_id, _) = draft_import(&api, owner, &TreeSpec::default()).await;
    let path = format!("/api/v1/imports/{import}/complete");

    let contribute = api
        .post_json(
            owner,
            &path,
            &json!({"visibility": "contribute", "confirm_warnings": true}),
        )
        .await;
    assert_eq!(contribute.status, 422, "{}", contribute.text());
    assert_eq!(contribute.code(), "NOT_AVAILABLE");
    assert_eq!(
        contribute.json()["errors"],
        json!([{"field": "visibility", "code": "NOT_AVAILABLE"}])
    );
    for body in [
        json!({"visibility": "public", "confirm_warnings": true}),
        json!({"visibility": "private"}),
        json!({"visibility": "private", "confirm_warnings": "yes"}),
        json!({"visibility": "private", "confirm_warnings": true, "extra": 1}),
    ] {
        let reply = api.post_json(owner, &path, &body).await;
        assert_eq!(reply.status, 422, "{body}");
        assert_eq!(reply.code(), "VALIDATION_FAILED", "{body}");
    }
    assert_eq!(test_state(&api, test_id).await, "draft");
    assert!(api.events(COMPLETED).await.is_empty());
    let nothing = api
        .send(api.as_user(
            support::post(&path).json(&json!({"visibility": "private", "confirm_warnings": true})),
            owner,
        ))
        .await;
    assert_eq!(nothing.status, 400, "the key is required");
}

#[tokio::test]
async fn f01_r13_book_with_two_tests_completes_one_at_a_time() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let import = api.import_in_preview(owner).await;
    let set = api.seed_set(owner.user_id, "Book").await;
    let clean = TreeSpec::default();
    let rough = TreeSpec {
        unanswered: vec![1],
        ..TreeSpec::default()
    };
    // The second test is made first, so only its number puts it second.
    let mut second = SeedTest::new("Test 2", &rough);
    second.test_set_id = Some(set);
    second.number = Some(2);
    second.import_id = Some(import);
    let two = api.seed_draft(owner.user_id, &second).await;
    let mut first = SeedTest::new("Test 1", &clean);
    first.test_set_id = Some(set);
    first.number = Some(1);
    first.import_id = Some(import);
    let one = api.seed_draft(owner.user_id, &first).await;

    let shown = api.section_get(owner, import, "listening").await.json();
    assert_eq!(shown["warnings"], json!([]), "test 1 is shown first");

    let done = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(done.json(), json!({"test_ids": [one.test_id]}));
    assert_eq!(import_row(&api, import).await.0, "preview");
    assert_eq!(test_state(&api, two.test_id).await, "draft");
    let next = api.section_get(owner, import, "listening").await.json();
    assert_eq!(
        next["warnings"],
        json!([{"code": "NO_ANSWER", "question": 1}])
    );

    let refused = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(refused.code(), "WARNINGS_NOT_CONFIRMED");
    let second_done = api
        .complete_import(owner, import, true, Uuid::now_v7())
        .await;
    assert_eq!(second_done.status, 200, "{}", second_done.text());
    assert_eq!(second_done.json(), json!({"test_ids": [two.test_id]}));
    assert_eq!(import_row(&api, import).await.0, "completed");
    assert_eq!(api.events(COMPLETED).await.len(), 2);

    let again = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(
        again.json(),
        json!({"test_ids": [one.test_id, two.test_id]})
    );
    assert_eq!(
        api.events(COMPLETED).await.len(),
        2,
        "a repeat writes nothing"
    );
}

async fn answer_rows(api: &Api, version: Uuid) -> Vec<(i32, String, Value, bool)> {
    sqlx::query_as(
        "SELECT q.number, a.source, a.accepted, a.superseded_at IS NOT NULL \
         FROM answers a JOIN questions q ON q.id = a.question_id \
         WHERE q.section_version_id = $1 ORDER BY q.number, a.created_at, a.id",
    )
    .bind(version)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f01_r28_complete_does_not_change_what_the_user_corrected() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (import, test_id, version_id) = draft_import(
        &api,
        owner,
        &TreeSpec {
            both: vec![5],
            ..TreeSpec::default()
        },
    )
    .await;
    api.clock.advance(60);
    let read = api.section_get(owner, import, "listening").await;
    let tag = read.header("etag").unwrap();
    let edit = json!([{"op": "set_answer", "op_id": op_id(), "question": 5, "accepted": ["mine"]}]);
    let edited = api
        .section_patch(owner, import, "listening", Some(&tag), &edit)
        .await;
    assert_eq!(edited.status, 200);
    let before = answer_rows(&api, version_id).await;
    assert_eq!(before.iter().filter(|row| row.0 == 5).count(), 3);

    let done = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(answer_rows(&api, version_id).await, before);

    let spec = TreeSpec::default();
    let content = listening_content(&spec, &[]);
    let mut tx = api.db.pool.begin().await.unwrap();
    let saved = save_section_draft(
        &mut tx,
        api.db.ctx(),
        owner.user_id,
        test_id,
        Skill::Listening,
        None,
        &content,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(saved.number, 2);
    assert_ne!(saved.version_id, version_id);
    assert_eq!(answer_rows(&api, version_id).await, before);
    assert_eq!(
        version_state(&api, version_id).await,
        ("complete".to_owned(), true)
    );
    let user_row = before
        .iter()
        .find(|row| row.0 == 5 && row.1 == "user")
        .unwrap();
    assert_eq!(user_row.2, json!(["mine"]));
}

#[tokio::test]
async fn f01_r19_complete_is_one_transaction() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (import, test_id, version_id) = draft_import(&api, owner, &TreeSpec::default()).await;
    let before = import_row(&api, import).await;
    for sql in [
        "CREATE FUNCTION refuse_completed_event() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'the event cannot be written'; END $$",
        "CREATE TRIGGER refuse_completed_event BEFORE INSERT ON outbox_events FOR EACH ROW \
         WHEN (NEW.subject = 'content.test.completed.v1') EXECUTE FUNCTION refuse_completed_event()",
    ] {
        sqlx::query(sql).execute(&api.db.pool).await.unwrap();
    }
    let key = Uuid::now_v7();
    let failed = api.complete_import(owner, import, false, key).await;
    assert_eq!(failed.status, 500, "{}", failed.text());
    assert_eq!(test_state(&api, test_id).await, "draft");
    assert_eq!(
        version_state(&api, version_id).await,
        ("draft".to_owned(), false)
    );
    assert_eq!(import_row(&api, import).await, before);
    assert!(api.events(COMPLETED).await.is_empty());

    sqlx::query("DROP TRIGGER refuse_completed_event ON outbox_events")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let retry = api.complete_import(owner, import, false, key).await;
    assert_eq!(
        retry.status,
        200,
        "the same key works again: {}",
        retry.text()
    );
    assert_eq!(api.events(COMPLETED).await.len(), 1);
}
