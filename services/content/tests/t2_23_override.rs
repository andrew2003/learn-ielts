//! A person's own correction of an answer after the test is finished.

#![cfg(test)]

use crate::support;

use content::domain::answers::Source;
use content::domain::tree::{AnswerGroup, AnswerOrder};
use content::store::answers::effective_answers;
use serde_json::{Value, json};
use support::{
    Api, Caller, Reply, SeedTest, TreeSpec, answer, delete, get, listening_content, put,
};
use uuid::Uuid;

const CORRECTED: &str = "content.answer.corrected.v1";

struct Fixture {
    api: Api,
    owner: Caller,
    version_id: Uuid,
    test_id: Uuid,
}

/// A finished test; questions 39 and 40 are one "in either order" group.
async fn fixture() -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec::default();
    let mut content = listening_content(&spec, &[]);
    content.answer_groups = vec![AnswerGroup {
        questions: vec![39, 40],
        accepted_set: vec!["north".to_owned(), "south".to_owned()],
        order: AnswerOrder::Any,
    }];
    for group in &mut content.groups {
        for question in &mut group.questions {
            if question.number >= 39 {
                let mut grouped = answer(
                    Source::Original,
                    &[if question.number == 39 {
                        "north"
                    } else {
                        "south"
                    }],
                );
                grouped.answer_group = Some(0);
                question.answers = vec![grouped];
            }
        }
    }
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Overrides", &spec),
            &content,
            vec![],
        )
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
    // The test was finished a minute ago.
    api.clock.advance(60);
    Fixture {
        api,
        owner,
        version_id: seeded.version_id,
        test_id: seeded.test_id,
    }
}

async fn question(fx: &Fixture, number: i32) -> Uuid {
    sqlx::query_scalar("SELECT id FROM questions WHERE section_version_id = $1 AND number = $2")
        .bind(fx.version_id)
        .bind(number)
        .fetch_one(&fx.api.db.pool)
        .await
        .unwrap()
}

fn override_path(question: Uuid) -> String {
    format!("/api/v1/questions/{question}/answer-override")
}

async fn put_override(fx: &Fixture, who: Caller, question: Uuid, body: &Value) -> Reply {
    fx.api
        .send(
            fx.api
                .as_user(put(&override_path(question)).fresh_key().json(body), who),
        )
        .await
}

async fn delete_override(fx: &Fixture, who: Caller, question: Uuid) -> Reply {
    fx.api
        .send(
            fx.api
                .as_user(delete(&override_path(question)).fresh_key(), who),
        )
        .await
}

async fn history(fx: &Fixture, who: Caller, question: Uuid) -> Reply {
    fx.api
        .send(fx.api.as_user(
            get(&format!("/api/v1/questions/{question}/answer-history")),
            who,
        ))
        .await
}

async fn effective(fx: &Fixture, user: Uuid, number: i32) -> (Source, Vec<String>) {
    let (answers, _) = effective_answers(&fx.api.db.pool, fx.version_id, user)
        .await
        .unwrap();
    let found = answers.into_iter().find(|a| a.number == number).unwrap();
    (found.source, found.accepted)
}

async fn live_user_rows(fx: &Fixture, question: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM answers WHERE question_id = $1 AND source = 'user' \
         AND superseded_at IS NULL",
    )
    .bind(question)
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f01_r08_override_changes_only_the_caller() {
    let fx = fixture().await;
    let q = question(&fx, 5).await;
    let other = Caller::new();
    let original = (Source::Original, vec!["a5".to_owned()]);
    assert_eq!(effective(&fx, fx.owner.user_id, 5).await, original);

    let put_a = put_override(&fx, fx.owner, q, &json!({"accepted": ["mine", "my"]})).await;
    assert_eq!(put_a.status, 200, "{}", put_a.text());
    let body = put_a.json();
    assert!(Uuid::parse_str(body["correction_id"].as_str().unwrap()).is_ok());
    assert_eq!(body["version"], 1);
    assert_eq!(
        effective(&fx, fx.owner.user_id, 5).await,
        (Source::User, vec!["mine".to_owned(), "my".to_owned()])
    );
    assert_eq!(effective(&fx, other.user_id, 5).await, original);

    // A second person's row does not collide with the first.
    sqlx::query(
        "INSERT INTO answers (id, question_id, source, accepted, created_by, created_at) \
         VALUES ($1, $2, 'user', '[\"theirs\"]', $3, now())",
    )
    .bind(Uuid::now_v7())
    .bind(q)
    .bind(other.user_id)
    .execute(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(live_user_rows(&fx, q).await, 2);
    assert_eq!(
        effective(&fx, other.user_id, 5).await,
        (Source::User, vec!["theirs".to_owned()])
    );

    let again = put_override(&fx, fx.owner, q, &json!({"accepted": ["better"]})).await;
    assert_eq!(again.status, 200);
    assert_ne!(again.json()["correction_id"], body["correction_id"]);
    assert_eq!(live_user_rows(&fx, q).await, 2);

    let removed = delete_override(&fx, fx.owner, q).await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    assert_eq!(effective(&fx, fx.owner.user_id, 5).await, original);
    assert_eq!(
        effective(&fx, other.user_id, 5).await,
        (Source::User, vec!["theirs".to_owned()])
    );
    assert_eq!(delete_override(&fx, fx.owner, q).await.status, 404);

    // Original, three corrections of the owner (two superseded by the next, one by the delete);
    // none of the other person's.
    let listed = history(&fx, fx.owner, q).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    let items = listed.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 3, "{items:?}");
    assert_eq!(items.iter().filter(|item| item["mine"] == true).count(), 2);
    assert!(
        items
            .iter()
            .all(|item| item["accepted"] != json!(["theirs"]))
    );
    assert_eq!(items[0]["accepted"], json!(["better"]));
    assert_eq!(items[0]["source"], "user");
    assert!(items[0]["superseded_at"].is_string());
    assert_eq!(items[2]["source"], "original");
    assert!(items[2].get("superseded_at").is_none());
}

#[tokio::test]
async fn f01_r08_override_of_somebody_elses_question_is_a_404() {
    let fx = fixture().await;
    let q = question(&fx, 5).await;
    let stranger = Caller::new();
    let body = json!({"accepted": ["x"]});
    let denied = put_override(&fx, stranger, q, &body).await;
    let missing = put_override(&fx, stranger, Uuid::now_v7(), &body).await;
    assert_eq!(denied.status, 404);
    assert_eq!(denied.without_trace(), missing.without_trace());
    // Access comes before validation: nothing is learned from a 422.
    assert_eq!(
        put_override(&fx, stranger, q, &json!({"accepted": []}))
            .await
            .status,
        404
    );
    assert_eq!(delete_override(&fx, stranger, q).await.status, 404);
    assert_eq!(history(&fx, stranger, q).await.status, 404);
    assert_eq!(live_user_rows(&fx, q).await, 0);
    assert!(fx.api.events(CORRECTED).await.is_empty());

    sqlx::query("UPDATE tests SET withdrawn_at = now() WHERE id = $1")
        .bind(fx.test_id)
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    assert_eq!(put_override(&fx, fx.owner, q, &body).await.status, 404);
}

#[tokio::test]
async fn f01_r08_override_emits_one_event_in_the_same_transaction() {
    let fx = fixture().await;
    let q = question(&fx, 5).await;
    let body = json!({"accepted": ["SECRETANSWER"], "note": "SECRETNOTE"});

    for sql in [
        "CREATE FUNCTION refuse_corrected_event() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'the event cannot be written'; END $$",
        "CREATE TRIGGER refuse_corrected_event BEFORE INSERT ON outbox_events FOR EACH ROW \
         WHEN (NEW.subject = 'content.answer.corrected.v1') \
         EXECUTE FUNCTION refuse_corrected_event()",
    ] {
        sqlx::query(sql).execute(&fx.api.db.pool).await.unwrap();
    }
    let key = Uuid::now_v7();
    let send = |key: Uuid| {
        fx.api.send(
            fx.api
                .as_user(put(&override_path(q)).key(key).json(&body), fx.owner),
        )
    };
    let failed = send(key).await;
    assert_eq!(failed.status, 500, "{}", failed.text());
    assert_eq!(
        live_user_rows(&fx, q).await,
        0,
        "the row went with the event"
    );
    assert!(fx.api.events(CORRECTED).await.is_empty());

    sqlx::query("DROP TRIGGER refuse_corrected_event ON outbox_events")
        .execute(&fx.api.db.pool)
        .await
        .unwrap();
    let done = send(key).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let replay = send(key).await;
    assert_eq!(replay.status, 200);
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(replay.json(), done.json());
    assert_eq!(live_user_rows(&fx, q).await, 1);

    let events = fx.api.events(CORRECTED).await;
    assert_eq!(events.len(), 1);
    let payload = &events[0];
    assert_eq!(payload["scope"], "user");
    assert_eq!(payload["user_id"], json!(fx.owner.user_id));
    assert_eq!(payload["question_id"], json!(q));
    assert_eq!(payload["version"], 1);
    assert_eq!(payload["version_id"], json!(fx.version_id));
    assert_eq!(payload["correction_id"], done.json()["correction_id"]);
    assert!(!events[0].to_string().contains("SECRET"));
    let user: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM outbox_events WHERE subject = 'content.answer.corrected.v1'",
    )
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(user, Some(fx.owner.user_id));

    assert_eq!(delete_override(&fx, fx.owner, q).await.status, 200);
    assert_eq!(fx.api.events(CORRECTED).await.len(), 2);
}

#[tokio::test]
async fn f01_r08_override_validation() {
    let fx = fixture().await;
    let q = question(&fx, 5).await;
    let grouped = question(&fx, 39).await;
    let many: Vec<String> = (0..21).map(|n| format!("a{n}")).collect();
    let cases: Vec<(Uuid, Value, &str, &str)> = vec![
        (q, json!({"accepted": []}), "accepted", "REQUIRED"),
        (q, json!({}), "accepted", "REQUIRED"),
        (
            q,
            json!({"accepted": many}),
            "accepted",
            "TOO_MANY_VARIANTS",
        ),
        (
            q,
            json!({"accepted": ["x".repeat(201)]}),
            "accepted[0]",
            "INVALID",
        ),
        (
            q,
            json!({"accepted": ["Cat", "cat"]}),
            "accepted[1]",
            "DUPLICATE",
        ),
        (
            q,
            json!({"accepted": ["a"], "note": "n".repeat(501)}),
            "note",
            "INVALID",
        ),
        (
            q,
            json!({"accepted": ["a"], "extra": 1}),
            "extra",
            "UNKNOWN_FIELD",
        ),
        (
            grouped,
            json!({"accepted": ["a"]}),
            "accepted",
            "ANSWER_GROUP",
        ),
    ];
    for (target, body, field, code) in cases {
        let reply = put_override(&fx, fx.owner, target, &body).await;
        assert_eq!(reply.status, 422, "{body}: {}", reply.text());
        let errors = reply.json()["errors"].clone();
        assert_eq!(errors[0]["field"], field, "{body}");
        assert_eq!(errors[0]["code"], code, "{body}");
    }
    assert_eq!(live_user_rows(&fx, q).await, 0);
    assert!(fx.api.events(CORRECTED).await.is_empty());
    let ok = put_override(
        &fx,
        fx.owner,
        q,
        &json!({"accepted": ["x".repeat(200)], "note": "n".repeat(500)}),
    )
    .await;
    assert_eq!(ok.status, 200, "{}", ok.text());
    let no_key = fx
        .api
        .send(fx.api.as_user(
            put(&override_path(q)).json(&json!({"accepted": ["a"]})),
            fx.owner,
        ))
        .await;
    assert_eq!(no_key.status, 400);
}

#[test]
fn f01_r08_the_override_migration_passes_the_lint() {
    let sql = include_str!("../migrations/20261217000001_content_answer_overrides.sql");
    assert_eq!(
        common::db::lint::check_contents(
            common::db::Service::Content,
            "20261217000001_content_answer_overrides.sql",
            sql
        ),
        vec![]
    );
}
