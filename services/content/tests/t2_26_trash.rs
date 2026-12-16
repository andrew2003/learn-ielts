//! The trash and the drafts nobody touched (F01-R31).
#![cfg(test)]

use crate::support;

use content::store::trash::purge_trashed;
use serde_json::json;
use support::{Api, Caller, SeedTest, TreeSpec, get, post};
use time::Duration;
use uuid::Uuid;

const DAY: i64 = 86_400;

async fn made(api: &Api, owner: Caller, title: &str) -> Uuid {
    api.finished_test(owner, title, &TreeSpec::default())
        .await
        .test_id
}

async fn tests_left(api: &Api) -> i64 {
    api.db.count("SELECT count(*) FROM tests").await
}

#[tokio::test]
async fn f01_r31_delete_goes_to_the_trash_and_comes_back() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let stranger = Caller::new();
    let set = api.seed_set(owner.user_id, "Book").await;
    let spec = TreeSpec::default();
    let mut seed = SeedTest::new("In a book", &spec);
    seed.test_set_id = Some(set);
    seed.number = Some(1);
    let seeded = api.seed_complete(owner.user_id, &seed).await;
    let id = seeded.test_id;
    let section = api.section_of(id).await;
    api.put_label(id, "topic", 0, 0, "user", "education").await;
    api.put_label(id, "question_type", 0, 1, "ai", "matching")
        .await;
    let before = api.get_test_as(owner, id).await.json();

    let stranger_delete = api.delete_test_as(stranger, id).await;
    assert_eq!(stranger_delete.status, 404);
    let deleted = api.delete_test_as(owner, id).await;
    assert_eq!(deleted.status, 204, "{}", deleted.text());
    assert_eq!(api.delete_test_as(owner, id).await.status, 404);

    assert!(Api::ids_of(&api.list_tests(owner, "").await).is_empty());
    assert_eq!(api.get_test_as(owner, id).await.status, 404);
    let book = api
        .send(api.as_user(get(&format!("/api/v1/test-sets/{set}")), owner))
        .await;
    assert_eq!(
        book.status, 404,
        "a book with no visible test is not listed"
    );
    let snapshot = api
        .send(
            api.as_service(
                post("/internal/v1/snapshots")
                    .fresh_key()
                    .json(&json!({"section_id": section, "user_id": owner.user_id})),
                "practice",
            ),
        )
        .await;
    assert_eq!(snapshot.status, 404, "{}", snapshot.text());

    let trash = api.trash_as(owner).await;
    assert_eq!(trash.status, 200, "{}", trash.text());
    let item = &trash.json()["items"][0];
    assert_eq!(item["id"], id.to_string());
    assert_eq!(item["title"], "In a book");
    assert_eq!(item["skills"], json!(["listening"]));
    let deleted_at = time::OffsetDateTime::parse(
        item["deleted_at"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    let purge_at = time::OffsetDateTime::parse(
        item["purge_at"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert_eq!(purge_at - deleted_at, Duration::days(30));
    assert!(Api::ids_of(&api.trash_as(stranger).await).is_empty());
    assert_eq!(api.restore_test_as(stranger, id).await.status, 404);

    let restored = api.restore_test_as(owner, id).await;
    assert_eq!(restored.status, 200, "{}", restored.text());
    assert_eq!(restored.json()["id"], id.to_string());
    assert_eq!(api.get_test_as(owner, id).await.json(), before);
    assert_eq!(Api::ids_of(&api.list_tests(owner, "").await), [id]);
    assert_eq!(api.db.count("SELECT count(*) FROM test_labels").await, 2);
    assert_eq!(
        api.restore_test_as(owner, id).await.status,
        404,
        "not in the trash any more"
    );
    assert!(Api::ids_of(&api.trash_as(owner).await).is_empty());
}

#[tokio::test]
async fn f01_r31_trash_is_purged_after_thirty_days() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let other = Caller::new();
    let mine = made(&api, owner, "Mine").await;
    let theirs = made(&api, other, "Theirs").await;
    let live = made(&api, owner, "Live").await;
    api.put_label(mine, "topic", 0, 0, "user", "education")
        .await;
    assert_eq!(api.delete_test_as(owner, mine).await.status, 204);
    assert_eq!(api.delete_test_as(other, theirs).await.status, 204);

    api.clock.advance(29 * DAY);
    assert_eq!(purge_trashed(&api.db.pool, api.now()).await.unwrap(), 0);
    assert_eq!(tests_left(&api).await, 3);
    let listed = api.trash_as(owner).await;
    assert_eq!(Api::ids_of(&listed), [mine], "still in the trash on day 29");

    api.clock.advance(2 * DAY);
    assert_eq!(
        api.restore_test_as(owner, mine).await.status,
        404,
        "too late to restore on day 31"
    );
    assert!(Api::ids_of(&api.trash_as(owner).await).is_empty());
    assert_eq!(purge_trashed(&api.db.pool, api.now()).await.unwrap(), 2);
    assert_eq!(tests_left(&api).await, 1);
    assert_eq!(api.db.count("SELECT count(*) FROM sections").await, 1);
    assert_eq!(api.db.count("SELECT count(*) FROM test_labels").await, 0);
    assert_eq!(Api::ids_of(&api.list_tests(owner, "").await), [live]);
    assert_eq!(api.get_test_as(owner, live).await.status, 200);
    assert_eq!(purge_trashed(&api.db.pool, api.now()).await.unwrap(), 0);
}

#[tokio::test]
async fn f01_r31_the_sweeper_takes_a_batch_at_a_time_and_keeps_files() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let seeded = api
        .finished_test(owner, "With audio", &TreeSpec::default())
        .await;
    let files_before = api.db.count("SELECT count(*) FROM files").await;
    assert!(files_before > 0);
    assert_eq!(api.delete_test_as(owner, seeded.test_id).await.status, 204);
    api.clock.advance(31 * DAY);
    assert_eq!(purge_trashed(&api.db.pool, api.now()).await.unwrap(), 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM files").await,
        files_before,
        "no file row is deleted by a purge"
    );
}

#[tokio::test]
async fn f01_r31_restore_conflicts_on_book_number() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let set = api.seed_set(owner.user_id, "Book").await;
    let spec = TreeSpec::default();
    let mut first = SeedTest::new("Test 1", &spec);
    first.test_set_id = Some(set);
    first.number = Some(1);
    let old = api.seed_complete(owner.user_id, &first).await.test_id;
    assert_eq!(api.delete_test_as(owner, old).await.status, 204);
    let mut again = SeedTest::new("Test 1 again", &spec);
    again.test_set_id = Some(set);
    again.number = Some(1);
    let taken = api.seed_complete(owner.user_id, &again).await.test_id;

    let reply = api.restore_test_as(owner, old).await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "NUMBER_TAKEN");
    assert_eq!(Api::ids_of(&api.trash_as(owner).await), [old]);
    assert_eq!(Api::ids_of(&api.list_tests(owner, "").await), [taken]);
}

#[tokio::test]
async fn f01_r31_old_draft_is_flagged_not_deleted() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let old = api.import_in_preview(owner).await;
    let recent = api.import_in_preview(owner).await;
    let finished = api.import_in_preview(owner).await;
    for (id, days, state) in [
        (old, 91, "preview"),
        (recent, 89, "preview"),
        (finished, 200, "completed"),
    ] {
        sqlx::query("UPDATE imports SET updated_at = $2, state = $3 WHERE id = $1")
            .bind(id)
            .bind(api.now() - Duration::days(days))
            .bind(state)
            .execute(&api.db.pool)
            .await
            .unwrap();
    }
    let reply = api
        .send(api.as_user(get("/api/v1/imports?limit=100"), owner))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let flag = |id: Uuid| -> bool {
        reply.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id.to_string())
            .unwrap()["stale"]
            .as_bool()
            .unwrap()
    };
    assert!(flag(old));
    assert!(!flag(recent));
    assert!(!flag(finished));

    api.clock.advance(400 * DAY);
    purge_trashed(&api.db.pool, api.now()).await.unwrap();
    assert_eq!(api.db.count("SELECT count(*) FROM imports").await, 3);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM imports WHERE deleted_at IS NOT NULL")
            .await,
        0,
        "nothing deletes or trashes a draft by itself"
    );
}

#[test]
fn f01_r31_the_new_migrations_pass_the_lint() {
    for (name, sql) in [
        (
            "20261220000001_content_labels.sql",
            include_str!("../migrations/20261220000001_content_labels.sql"),
        ),
        (
            "20261220000002_content_ai_lessons.sql",
            include_str!("../migrations/20261220000002_content_ai_lessons.sql"),
        ),
    ] {
        assert_eq!(
            common::db::lint::check_contents(common::db::Service::Content, name, sql),
            vec![],
            "{name}"
        );
    }
}
