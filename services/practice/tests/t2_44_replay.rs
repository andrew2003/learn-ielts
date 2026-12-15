//! Sending the grading events again.

#![cfg(test)]

mod support;

use std::process::Command;

use common::db::{Service, ServiceCredential};
use practice::replay::{GRADED_SUBJECT, REGRADED_SUBJECT, Scope, parse_args, replay_graded};
use serde_json::json;
use sqlx::PgPool;
use support::Db;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const EXE: &str = env!("CARGO_BIN_EXE_practice-replay");

/// One published event of `subject` with a failed first try on record.
async fn published(pool: &PgPool, subject: &str, user: Uuid, at: OffsetDateTime) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO outbox_events (event_id, subject, payload, user_id, trace_id, \
         schema_version, occurred_at, created_at, published_at, attempts, next_attempt_at, \
         last_error) VALUES ($1, $2, $3, $4, 'trace', 1, $5, $5, $5, 3, $5, 'earlier failure')",
    )
    .bind(id)
    .bind(subject)
    .bind(json!({"attempt_id": Uuid::now_v7(), "user_id": user}))
    .bind(user)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
    id
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Row {
    event_id: Uuid,
    subject: String,
    payload: serde_json::Value,
    published: bool,
    attempts: i32,
    next_attempt_at: OffsetDateTime,
    last_error: Option<String>,
}

async fn rows(pool: &PgPool) -> Vec<Row> {
    sqlx::query_as(
        "SELECT event_id, subject, payload, published_at IS NOT NULL AS published, attempts, \
         next_attempt_at, last_error FROM outbox_events ORDER BY event_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f02_r02_replay_twice_does_not_double_anything() {
    let db = Db::new().await;
    let then = OffsetDateTime::now_utc() - Duration::hours(1);
    let user = Uuid::now_v7();
    for _ in 0..3 {
        published(&db.pool, GRADED_SUBJECT, user, then).await;
    }
    let other = published(&db.pool, "practice.attempt.submitted.v1", user, then).await;
    let before = rows(&db.pool).await;

    let now = OffsetDateTime::now_utc();
    assert_eq!(replay_graded(&db.pool, now, Scope::All).await.unwrap(), 3);
    let after = rows(&db.pool).await;
    assert_eq!(after.len(), 4, "no row was added or removed");
    for (old, new) in before.iter().zip(&after) {
        assert_eq!(old.event_id, new.event_id, "the old ids stay");
        assert_eq!(old.payload, new.payload);
        if new.subject == GRADED_SUBJECT {
            assert!(!new.published);
            assert_eq!(new.attempts, 0);
            assert_eq!(new.last_error, None);
            assert!(new.next_attempt_at > old.next_attempt_at);
        } else {
            assert_eq!(old, new, "{other}: only graded events are touched");
        }
    }

    assert_eq!(replay_graded(&db.pool, now, Scope::All).await.unwrap(), 3);
    assert_eq!(rows(&db.pool).await.len(), 4);
    assert_eq!(db.count("SELECT count(*) FROM outbox_events").await, 4);
}

#[tokio::test]
async fn f02_r02_replay_of_one_user_leaves_the_others() {
    let db = Db::new().await;
    let then = OffsetDateTime::now_utc() - Duration::hours(1);
    let (mine, theirs) = (Uuid::now_v7(), Uuid::now_v7());
    published(&db.pool, GRADED_SUBJECT, mine, then).await;
    published(&db.pool, GRADED_SUBJECT, mine, then).await;
    published(&db.pool, GRADED_SUBJECT, theirs, then).await;
    let now = OffsetDateTime::now_utc();
    assert_eq!(
        replay_graded(&db.pool, now, Scope::User(mine))
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        db.count("SELECT count(*) FROM outbox_events WHERE published_at IS NULL")
            .await,
        2
    );
    assert_eq!(
        replay_graded(&db.pool, now, Scope::User(Uuid::now_v7()))
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn f01_r08_replay_rearms_regraded_rows() {
    let db = Db::new().await;
    let then = OffsetDateTime::now_utc() - Duration::hours(1);
    let (mine, theirs) = (Uuid::now_v7(), Uuid::now_v7());
    published(&db.pool, GRADED_SUBJECT, mine, then).await;
    published(&db.pool, REGRADED_SUBJECT, mine, then).await;
    published(&db.pool, REGRADED_SUBJECT, theirs, then).await;
    let other = published(&db.pool, "practice.attempt.submitted.v1", mine, then).await;
    let before = rows(&db.pool).await;
    let now = OffsetDateTime::now_utc();

    assert_eq!(
        replay_graded(&db.pool, now, Scope::User(mine))
            .await
            .unwrap(),
        2
    );
    let after = rows(&db.pool).await;
    for (old, new) in before.iter().zip(&after) {
        assert_eq!((old.event_id, &old.payload), (new.event_id, &new.payload));
        let armed = new.subject == GRADED_SUBJECT
            || (new.subject == REGRADED_SUBJECT && new.next_attempt_at > old.next_attempt_at);
        if new.event_id == other {
            assert_eq!(old, new, "other events are not touched");
        } else if armed {
            assert!(!new.published && new.attempts == 0 && new.last_error.is_none());
        }
    }
    assert_eq!(
        db.count("SELECT count(*) FROM outbox_events WHERE published_at IS NULL")
            .await,
        2
    );
    assert_eq!(replay_graded(&db.pool, now, Scope::All).await.unwrap(), 3);
    assert_eq!(db.count("SELECT count(*) FROM outbox_events").await, 4);
}

#[test]
fn f02_r02_replay_arguments_are_exactly_one_of_two() {
    let args = |list: &[&str]| -> Vec<String> { list.iter().map(|a| (*a).to_owned()).collect() };
    assert_eq!(parse_args(&args(&["--all"])), Ok(Scope::All));
    let user = Uuid::now_v7();
    assert_eq!(
        parse_args(&args(&["--user-id", &user.to_string()])),
        Ok(Scope::User(user))
    );
    for bad in [
        args(&[]),
        args(&["--all", "--user-id", &user.to_string()]),
        args(&["--user-id", "not-a-uuid"]),
        args(&["--user-id"]),
        args(&["--everything"]),
        args(&["--all", "--all"]),
    ] {
        assert!(parse_args(&bad).is_err(), "{bad:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r02_replay_command_arguments() {
    let db = Db::new().await;
    let then = OffsetDateTime::now_utc() - Duration::hours(1);
    let (mine, theirs) = (Uuid::now_v7(), Uuid::now_v7());
    published(&db.pool, GRADED_SUBJECT, mine, then).await;
    published(&db.pool, GRADED_SUBJECT, theirs, then).await;
    let url = db.db.url_for(
        Service::Practice.account(),
        &ServiceCredential::development(Service::Practice).password,
    );
    let run = move |args: Vec<String>, url: String| {
        tokio::task::spawn_blocking(move || {
            let output = Command::new(EXE)
                .args(&args)
                .env_clear()
                .env("DATABASE_URL", url)
                .output()
                .unwrap();
            (
                output.status.code(),
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        })
    };
    let waiting = || db.count("SELECT count(*) FROM outbox_events WHERE published_at IS NULL");

    for args in [
        vec![],
        vec!["--all".to_owned(), "--user-id".to_owned(), mine.to_string()],
        vec!["--user-id".to_owned(), "nope".to_owned()],
    ] {
        let (code, out, _) = run(args.clone(), url.clone()).await.unwrap();
        assert_eq!(code, Some(2), "{args:?}");
        assert!(out.is_empty());
        assert_eq!(waiting().await, 0, "no row changed");
    }

    let (code, out, err) = run(vec!["--user-id".to_owned(), mine.to_string()], url.clone())
        .await
        .unwrap();
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out.trim(), "replayed 1 events");
    assert_eq!(waiting().await, 1);

    let (code, out, _) = run(vec!["--all".to_owned()], url.clone()).await.unwrap();
    assert_eq!(code, Some(0));
    assert_eq!(out.trim(), "replayed 2 events");
    assert_eq!(waiting().await, 2);

    let (code, _, err) = run(
        vec!["--all".to_owned()],
        "postgres://x:y@127.0.0.1:1/none".to_owned(),
    )
    .await
    .unwrap();
    assert_eq!(code, Some(1));
    assert!(!err.contains("postgres://"), "no address in the text");
}
