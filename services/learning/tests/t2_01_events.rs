#![cfg(test)]

use common::db::{Service, lint};
use common::events::{Outcome, handle_delivery};
use learning::store::{error_instances, graded_events};
use serde_json::json;
use uuid::Uuid;

use crate::support;

use support::{Db, context, delivery, graded_payload, handler};

const GRADED: &str = "practice.attempt.graded.v1";
const REGRADED: &str = "practice.attempt.regraded.v1";

#[tokio::test]
async fn f09_r01_migrations_pass_the_lint_and_apply_twice() {
    let sql = include_str!("../migrations/20261216000001_learning_errors.sql");
    assert_eq!(
        lint::check_contents(Service::Learning, "20261216000001_learning_errors.sql", sql),
        vec![]
    );
    assert_eq!(
        lint::check_file_name("20261216000001_learning_errors.sql"),
        Ok(())
    );

    let db = Db::new().await;
    let before = db.count("SELECT count(*) FROM _sqlx_migrations").await;
    common::db::run_service_migrations(&db.pool, &learning::migrator())
        .await
        .unwrap();
    let after = db.count("SELECT count(*) FROM _sqlx_migrations").await;
    assert_eq!(before, after);
    for table in [
        "graded_events",
        "error_patterns",
        "error_instances",
        "diagnoses",
    ] {
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'learning' \
             AND table_name = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(found, 1, "{table}");
    }
}

#[tokio::test]
async fn f09_r01_same_event_delivered_twice_writes_one_row() {
    let db = Db::new().await;
    let (user, attempt, event) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let message = delivery(GRADED, event, Some(user), &graded_payload(user, attempt, 1));
    let first = handle_delivery(
        &db.pool,
        "learning-graded",
        &message,
        &handler(),
        &context(),
    )
    .await
    .unwrap();
    let second = handle_delivery(
        &db.pool,
        "learning-graded",
        &message,
        &handler(),
        &context(),
    )
    .await
    .unwrap();
    assert_eq!((first, second), (Outcome::Processed, Outcome::Duplicate));
    assert_eq!(db.count("SELECT count(*) FROM graded_events").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM processed_events").await, 1);

    let mut conn = db.pool.acquire().await.unwrap();
    let rows = graded_events::pending(&mut conn, 10).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].event_id, event);
    assert_eq!(rows[0].user_id, user);
    assert_eq!(rows[0].attempt_id, attempt);
    assert_eq!(rows[0].raw, 31);
    assert_eq!(rows[0].band, Some(7.0));
    assert_eq!(rows[0].flags, ["INTERRUPTED"]);
    assert_eq!(rows[0].wrong_question_ids.len(), 2);
    assert_eq!(rows[0].kind, graded_events::Kind::Graded);
}

#[tokio::test]
async fn f09_r01_replay_with_a_new_event_id_is_still_one_row() {
    let db = Db::new().await;
    let (user, attempt) = (Uuid::now_v7(), Uuid::now_v7());
    let payload = graded_payload(user, attempt, 1);
    for _ in 0..2 {
        let message = delivery(GRADED, Uuid::now_v7(), Some(user), &payload);
        let outcome = handle_delivery(
            &db.pool,
            "learning-graded",
            &message,
            &handler(),
            &context(),
        )
        .await
        .unwrap();
        assert_eq!(outcome, Outcome::Processed);
    }
    assert_eq!(db.count("SELECT count(*) FROM graded_events").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM processed_events").await, 2);
}

#[tokio::test]
async fn f09_r01_regraded_kind_comes_from_the_subject_and_keeps_correction_id() {
    let db = Db::new().await;
    let (user, attempt, correction) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let first = delivery(
        GRADED,
        Uuid::now_v7(),
        Some(user),
        &graded_payload(user, attempt, 1),
    );
    let mut payload = graded_payload(user, attempt, 2);
    payload["correction_id"] = json!(correction);
    let second = delivery(REGRADED, Uuid::now_v7(), Some(user), &payload);
    for message in [&first, &second] {
        let name = if message.subject == GRADED {
            "learning-graded"
        } else {
            "learning-regraded"
        };
        let outcome = handle_delivery(&db.pool, name, message, &handler(), &context())
            .await
            .unwrap();
        assert_eq!(outcome, Outcome::Processed);
    }
    assert_eq!(db.count("SELECT count(*) FROM graded_events").await, 2);
    let mut conn = db.pool.acquire().await.unwrap();
    let rows = graded_events::pending(&mut conn, 10).await.unwrap();
    let regraded: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == graded_events::Kind::Regraded)
        .collect();
    assert_eq!(regraded.len(), 1);
    assert_eq!(regraded[0].grade_version, 2);
    assert_eq!(regraded[0].correction_id, Some(correction));
    assert_eq!(regraded[0].attempt_id, attempt);
}

#[tokio::test]
async fn f09_r01_unknown_payload_fields_are_not_stored() {
    let db = Db::new().await;
    let (user, attempt) = (Uuid::now_v7(), Uuid::now_v7());
    let mut payload = graded_payload(user, attempt, 1);
    payload["answers"] = json!(["secret-answer-xyz"]);
    payload["essay"] = json!("secret-essay-xyz");
    payload["wrong_question_ids"] = json!([Uuid::now_v7()]);
    payload["section_ids"] = json!([Uuid::now_v7()]);
    payload["extra"] = json!({"nested": [{"transcript": "secret-transcript-xyz"}]});
    let message = delivery(GRADED, Uuid::now_v7(), Some(user), &payload);
    let outcome = handle_delivery(
        &db.pool,
        "learning-graded",
        &message,
        &handler(),
        &context(),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Outcome::Processed);
    let dump: String =
        sqlx::query_scalar("SELECT to_jsonb(graded_events)::text FROM graded_events")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(!dump.contains("secret"), "{dump}");
    assert!(!dump.contains("essay"), "{dump}");
    assert!(!dump.contains("answers"), "{dump}");
}

#[tokio::test]
async fn f09_r01_wrong_shape_or_other_user_writes_nothing() {
    let db = Db::new().await;
    let (user, attempt) = (Uuid::now_v7(), Uuid::now_v7());
    let good = graded_payload(user, attempt, 1);

    let mut no_attempt = good.clone();
    if let Some(map) = no_attempt.as_object_mut() {
        map.remove("attempt_id");
    }
    let mut zero_version = good.clone();
    zero_version["grade_version"] = json!(0);
    let mut wrong_skill = good.clone();
    wrong_skill["skill"] = json!("secret-skill-text");
    let mut bad_flag = good.clone();
    bad_flag["flags"] = json!(["secret flag text"]);
    let mut band_too_high = good.clone();
    band_too_high["band"] = json!(9.5);
    let mut negative_raw = good.clone();
    negative_raw["raw"] = json!(-1);

    let cases = [
        ("missing attempt_id", no_attempt, Some(user)),
        ("grade_version 0", zero_version, Some(user)),
        ("unknown skill", wrong_skill, Some(user)),
        ("bad flag", bad_flag, Some(user)),
        ("band over 9", band_too_high, Some(user)),
        ("negative raw", negative_raw, Some(user)),
        ("header of another user", good.clone(), Some(Uuid::now_v7())),
        ("no user header", good.clone(), None),
    ];
    for (name, payload, header_user) in cases {
        let message = delivery(GRADED, Uuid::now_v7(), header_user, &payload);
        let outcome = handle_delivery(
            &db.pool,
            "learning-graded",
            &message,
            &handler(),
            &context(),
        )
        .await
        .unwrap();
        assert!(
            matches!(outcome, Outcome::Retry { .. }),
            "{name}: {outcome:?}"
        );
    }
    assert_eq!(db.count("SELECT count(*) FROM graded_events").await, 0);
    assert_eq!(db.count("SELECT count(*) FROM processed_events").await, 0);
}

#[tokio::test]
async fn f09_r01_handler_error_text_has_no_payload_content() {
    use common::events::{EventHandler, ReceivedEvent};
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let mut payload = graded_payload(user, Uuid::now_v7(), 1);
    payload["skill"] = json!("secret-skill-text");
    let message = delivery(GRADED, Uuid::now_v7(), Some(user), &payload);
    let event = ReceivedEvent::parse(&message).unwrap();
    let mut transaction = db.pool.begin().await.unwrap();
    let error = handler()
        .handle(&mut transaction, &event)
        .await
        .unwrap_err();
    assert!(!error.to_string().contains("secret"), "{error}");
    let mut other_subject = event.clone();
    other_subject.subject = "practice.attempt.submitted.v1".to_owned();
    let error = handler()
        .handle(&mut transaction, &other_subject)
        .await
        .unwrap_err();
    assert!(!error.to_string().contains("secret"));
}

#[tokio::test]
async fn f09_r01_user_a_cannot_read_user_b_error() {
    let db = Db::new().await;
    let (user_a, user_b) = (Uuid::now_v7(), Uuid::now_v7());
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO error_instances (id, user_id, skill, attempt_id, question_id, question_number, \
         test_id, section_id, mode, cause, occurred_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', $3, $4, 7, $5, $6, 'exam', 'SPELLING', now(), now(), now())",
    )
    .bind(id)
    .bind(user_a)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(&db.pool)
    .await
    .unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    assert_eq!(
        error_instances::get_owned(&mut conn, user_b, id)
            .await
            .unwrap(),
        None
    );
    let own = error_instances::get_owned(&mut conn, user_a, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(own.cause.as_deref(), Some("SPELLING"));
    assert_eq!(own.question_number, 7);
    assert_eq!(
        error_instances::get_owned(&mut conn, user_a, Uuid::now_v7())
            .await
            .unwrap(),
        None
    );
}

async fn insert_instance(
    db: &Db,
    attempt: Uuid,
    question: Uuid,
    cause: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO error_instances (id, user_id, skill, attempt_id, question_id, question_number, \
         test_id, section_id, mode, cause, occurred_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', $3, $4, 1, $5, $6, 'exam', $7, now(), now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(attempt)
    .bind(question)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(cause)
    .execute(&db.pool)
    .await
    .map(|_| ())
}

async fn insert_diagnosis(
    db: &Db,
    speed: &str,
    keywords: serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO diagnoses (id, user_id, attempt_id, question_ids, op_id, replays, speed, \
         keyword_checks, final_cause, guessed, duration_ms, created_at) \
         VALUES ($1, $2, $3, ARRAY[$4]::uuid[], $5, 1, $6::numeric, $7, 'TRAP', false, 1000, now())",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(speed)
    .bind(keywords)
    .execute(&db.pool)
    .await
    .map(|_| ())
}

#[tokio::test]
async fn f09_r01_constraints_hold() {
    let db = Db::new().await;
    let (attempt, question) = (Uuid::now_v7(), Uuid::now_v7());
    insert_instance(&db, attempt, question, "SPELLING")
        .await
        .unwrap();
    assert!(
        insert_instance(&db, attempt, question, "SPELLING")
            .await
            .is_err(),
        "duplicate"
    );
    assert!(
        insert_instance(&db, Uuid::now_v7(), Uuid::now_v7(), "spelling")
            .await
            .is_err(),
        "lower-case cause"
    );
    insert_instance(&db, Uuid::now_v7(), Uuid::now_v7(), "SOME_OLD_CODE")
        .await
        .unwrap();

    insert_diagnosis(&db, "1.00", json!([])).await.unwrap();
    insert_diagnosis(
        &db,
        "1.00",
        json!([{"word": "a"}, {"word": "b"}, {"word": "c"}]),
    )
    .await
    .unwrap();
    assert!(
        insert_diagnosis(&db, "1.00", json!([{}, {}, {}, {}]))
            .await
            .is_err(),
        "four keyword checks"
    );
    assert!(
        insert_diagnosis(&db, "3.00", json!([])).await.is_err(),
        "speed 3.0"
    );
    assert!(
        insert_diagnosis(&db, "0.25", json!([])).await.is_err(),
        "speed 0.25"
    );

    let pattern_status = sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status, status_changed_at, \
         first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', 'FORM_COMPLETION', 'TRAP', 'done', now(), now(), now(), now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(&db.pool)
    .await;
    assert!(pattern_status.is_err(), "status done");
    let pattern_ok = sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status_changed_at, \
         first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', 'FORM_COMPLETION', 'TRAP', now(), now(), now(), now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(&db.pool)
    .await;
    assert!(pattern_ok.is_ok());
}
