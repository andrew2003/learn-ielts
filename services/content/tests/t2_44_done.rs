//! The copy "this learner has finished this section", fed by the grading events of practice.

#![cfg(test)]

use crate::support;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::events::{
    Delivery, EventContext, Outcome, SystemClock, UuidV7Generator, handle_delivery,
};
use content::domain::tree::Skill;
use content::driver::done_copy::DoneCopy;
use content::store::library::{TestFilter, list_tests};
use content::store::section_done::{Done, done_section_ids, insert_done};
use serde_json::{Value, json};
use support::{Api, SeedTest, TreeSpec};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

const GRADED: &str = "practice.attempt.graded.v1";
const CONSUMER: &str = "content-done-copy";

fn context() -> EventContext {
    EventContext {
        clock: Arc::new(SystemClock),
        ids: Arc::new(UuidV7Generator),
    }
}

fn payload(user: Uuid, attempt: Uuid, sections: &[Uuid], flags: &[&str]) -> Value {
    json!({
        "attempt_id": attempt,
        "user_id": user,
        "section_ids": sections,
        "grade_version": 1,
        "skill": "listening",
        "mode": "exam",
        "raw": 31,
        "band": 7.0,
        "flags": flags,
        "wrong_question_ids": [Uuid::now_v7()],
        "essay": "SECRET",
    })
}

fn delivery(event_id: Uuid, user_header: Option<Uuid>, payload: &Value) -> Delivery {
    let at = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let mut headers = vec![
        ("event-id".to_owned(), event_id.to_string()),
        ("occurred-at".to_owned(), at),
        ("schema-version".to_owned(), "1".to_owned()),
        ("trace-id".to_owned(), "trace-1".to_owned()),
    ];
    if let Some(user) = user_header {
        headers.push(("user-id".to_owned(), user.to_string()));
    }
    Delivery {
        subject: GRADED.to_owned(),
        headers,
        payload: payload.to_string().into_bytes(),
        delivery_count: 1,
    }
}

async fn feed(api: &Api, message: &Delivery) -> Result<Outcome, String> {
    handle_delivery(&api.db.pool, CONSUMER, message, &DoneCopy, &context())
        .await
        .map_err(|error| error.to_string())
}

async fn rows(api: &Api) -> i64 {
    api.db.count("SELECT count(*) FROM section_done").await
}

#[tokio::test]
async fn f02_r02_done_copy_ignores_a_duplicate_delivery() {
    let api = Api::with_memory().await;
    let (user, attempt, event) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let section = Uuid::now_v7();
    let body = payload(user, attempt, &[section], &["INTERRUPTED"]);
    let message = delivery(event, Some(user), &body);
    assert_eq!(feed(&api, &message).await, Ok(Outcome::Processed));
    assert_eq!(feed(&api, &message).await, Ok(Outcome::Duplicate));
    assert_eq!(rows(&api).await, 1);

    // The same attempt under a new event id (a replay by hand) is still one row.
    let again = delivery(Uuid::now_v7(), Some(user), &body);
    assert_eq!(feed(&api, &again).await, Ok(Outcome::Processed));
    assert_eq!(rows(&api).await, 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM processed_events").await,
        2
    );

    // What is stored: the person, the attempt, the section, skill, mode and time. Nothing else.
    let stored: Value = sqlx::query_scalar("SELECT to_jsonb(d) FROM section_done d")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let mut keys: Vec<&str> = stored
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "attempt_id",
            "graded_at",
            "mode",
            "section_id",
            "skill",
            "user_id"
        ]
    );
    assert!(!stored.to_string().contains("SECRET"));
    assert_eq!(stored["section_id"], json!(section));
    assert_eq!(stored["skill"], "listening");
    assert_eq!(stored["mode"], "exam");

    // A header for another user writes nothing and is an error (the event is retried, then kept).
    let before = rows(&api).await;
    let forged = delivery(
        Uuid::now_v7(),
        Some(Uuid::now_v7()),
        &payload(user, Uuid::now_v7(), &[Uuid::now_v7()], &[]),
    );
    assert!(matches!(
        feed(&api, &forged).await,
        Ok(Outcome::Retry { .. })
    ));
    let no_header = delivery(
        Uuid::now_v7(),
        None,
        &payload(user, Uuid::now_v7(), &[Uuid::now_v7()], &[]),
    );
    assert!(matches!(
        feed(&api, &no_header).await,
        Ok(Outcome::Retry { .. })
    ));
    assert_eq!(rows(&api).await, before);
}

#[tokio::test]
async fn f02_r02_group_selection_is_not_done() {
    let api = Api::with_memory().await;
    let user = Uuid::now_v7();
    let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
    let part = delivery(
        Uuid::now_v7(),
        Some(user),
        &payload(user, Uuid::now_v7(), &[first], &["GROUP_SELECTION"]),
    );
    assert_eq!(feed(&api, &part).await, Ok(Outcome::Processed));
    assert_eq!(rows(&api).await, 0);
    let retake = delivery(
        Uuid::now_v7(),
        Some(user),
        &payload(user, Uuid::now_v7(), &[second], &["RETAKE"]),
    );
    assert_eq!(feed(&api, &retake).await, Ok(Outcome::Processed));
    assert_eq!(rows(&api).await, 1);
    let done = done_section_ids(&api.db.pool, user, &[first, second])
        .await
        .unwrap();
    assert_eq!(done, BTreeSet::from([second]));
    assert!(
        done_section_ids(&api.db.pool, Uuid::now_v7(), &[first, second])
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn f02_r02_done_copy_reads_a_closed_shape() {
    let api = Api::with_memory().await;
    let user = Uuid::now_v7();
    let sections: Vec<Uuid> = (0..65).map(|_| Uuid::now_v7()).collect();
    for bad in [
        payload(user, Uuid::now_v7(), &sections, &[]),
        json!({"user_id": user}),
        {
            let mut body = payload(user, Uuid::now_v7(), &[Uuid::now_v7()], &[]);
            body["skill"] = json!("cooking");
            body
        },
    ] {
        let message = delivery(Uuid::now_v7(), Some(user), &bad);
        assert!(matches!(
            feed(&api, &message).await,
            Ok(Outcome::Retry { .. })
        ));
    }
    assert_eq!(rows(&api).await, 0);
}

#[tokio::test]
async fn f02_r02_replay_of_old_events_changes_nothing_in_content() {
    let api = Api::with_memory().await;
    let user = Uuid::now_v7();
    let messages: Vec<Delivery> = (0..3)
        .map(|_| {
            delivery(
                Uuid::now_v7(),
                Some(user),
                &payload(user, Uuid::now_v7(), &[Uuid::now_v7()], &[]),
            )
        })
        .collect();
    for message in &messages {
        assert_eq!(feed(&api, message).await, Ok(Outcome::Processed));
    }
    let done = rows(&api).await;
    let processed = api.db.count("SELECT count(*) FROM processed_events").await;
    for message in &messages {
        assert_eq!(feed(&api, message).await, Ok(Outcome::Duplicate));
    }
    assert_eq!(rows(&api).await, done);
    assert_eq!(
        api.db.count("SELECT count(*) FROM processed_events").await,
        processed
    );
}

struct Library {
    api: Api,
    owner: Uuid,
    /// `(test_id, section_id)`, oldest first.
    tests: Vec<(Uuid, Uuid)>,
}

async fn library(count: usize) -> Library {
    let api = Api::with_memory().await;
    let owner = Uuid::now_v7();
    let spec = TreeSpec::default();
    let mut tests = Vec::new();
    for n in 0..count {
        api.clock.advance(1);
        let seeded = api
            .seed_complete(owner, &SeedTest::new(&format!("Test {n}"), &spec))
            .await;
        let section: Uuid = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
            .bind(seeded.test_id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
        tests.push((seeded.test_id, section));
    }
    Library { api, owner, tests }
}

async fn mark_done(lib: &Library, user: Uuid, section: Uuid) {
    let mut tx = lib.api.db.pool.begin().await.unwrap();
    insert_done(
        &mut tx,
        &Done {
            user_id: user,
            attempt_id: Uuid::now_v7(),
            section_ids: &[section],
            skill: "listening",
            mode: "exam",
            graded_at: lib.api.now(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn ids(lib: &Library, done: Option<bool>, skill: Option<Skill>) -> Vec<Uuid> {
    let filter = TestFilter {
        done,
        skill,
        ..TestFilter::default()
    };
    list_tests(&lib.api.db.pool, lib.owner, &filter, 100, None)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect()
}

#[tokio::test]
async fn f03_r12_done_filter_and_paging() {
    let lib = library(25).await;
    let done_at: Vec<usize> = (0..25).filter(|n| n % 3 == 0).collect();
    for n in &done_at {
        mark_done(&lib, lib.owner, lib.tests[*n].1).await;
    }
    // Another person's rows never count.
    mark_done(&lib, Uuid::now_v7(), lib.tests[1].1).await;

    let done_ids: BTreeSet<Uuid> = done_at.iter().map(|n| lib.tests[*n].0).collect();
    let all: BTreeSet<Uuid> = lib.tests.iter().map(|(test, _)| *test).collect();
    for skill in [None, Some(Skill::Listening)] {
        let done: BTreeSet<Uuid> = ids(&lib, Some(true), skill).await.into_iter().collect();
        assert_eq!(done, done_ids);
        let fresh: BTreeSet<Uuid> = ids(&lib, Some(false), skill).await.into_iter().collect();
        assert_eq!(fresh, &all - &done_ids);
        assert_eq!(ids(&lib, None, skill).await.len(), 25);
    }
    // No section of that skill: nothing is done and nothing is listed.
    assert!(ids(&lib, Some(true), Some(Skill::Reading)).await.is_empty());
    assert!(
        ids(&lib, Some(false), Some(Skill::Reading))
            .await
            .is_empty()
    );

    // Pages of four, and rows added between two pages.
    let filter = TestFilter {
        done: Some(true),
        ..TestFilter::default()
    };
    let mut seen: Vec<Uuid> = Vec::new();
    let mut after = None;
    let mut added = false;
    loop {
        let page = list_tests(&lib.api.db.pool, lib.owner, &filter, 4, after)
            .await
            .unwrap();
        let more = page.len() > 4;
        let shown: Vec<_> = page.into_iter().take(4).collect();
        seen.extend(shown.iter().map(|row| row.id));
        after = shown.last().map(|row| (row.created_at, row.id));
        if !added {
            // One test ahead of the cursor and one already listed become done between pages.
            mark_done(&lib, lib.owner, lib.tests[24].1).await;
            mark_done(&lib, lib.owner, lib.tests[2].1).await;
            added = true;
        }
        if !more {
            break;
        }
    }
    let unique: BTreeSet<Uuid> = seen.iter().copied().collect();
    assert_eq!(unique.len(), seen.len(), "no test twice");
    assert!(done_ids.is_subset(&unique), "no test lost");
    assert!(
        unique.contains(&lib.tests[2].0),
        "a row added ahead is listed once"
    );
}

#[test]
fn f02_r02_the_done_migration_passes_the_lint() {
    let sql = include_str!("../migrations/20261217000002_content_section_done.sql");
    assert_eq!(
        common::db::lint::check_contents(
            common::db::Service::Content,
            "20261217000002_content_section_done.sql",
            sql
        ),
        vec![]
    );
}
