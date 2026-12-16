//! Error patterns: the lists, their order, "right again", fixed by the learner only, relapse and
//! the edit of one error (F09-R01 to F09-R07, F09-R11).

#![cfg(test)]

use crate::support;

use serde_json::{Value, json};
use support::{Api, attempt_detail, detail_question};
use time::{Duration, OffsetDateTime, Time};
use uuid::Uuid;

fn key() -> String {
    Uuid::now_v7().to_string()
}

async fn make_pattern(
    api: &Api,
    user: Uuid,
    code: &str,
    cause: &str,
    status: &str,
    fix_started_at: Option<OffsetDateTime>,
) -> Uuid {
    let id = Uuid::now_v7();
    let now = api.now();
    sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status, status_changed_at, \
         fix_started_at, fixed_at, first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', $3, $4, $5, $6, $7, \
                 CASE WHEN $5 = 'fixed' THEN $6 END, $6, $6, $6, $6)",
    )
    .bind(id)
    .bind(user)
    .bind(code)
    .bind(cause)
    .bind(status)
    .bind(now)
    .bind(fix_started_at)
    .execute(&api.db.pool)
    .await
    .unwrap();
    id
}

/// One wrong answer in the pattern; returns the error id and the question id.
async fn add_error(
    api: &Api,
    user: Uuid,
    pattern: Uuid,
    code: &str,
    at: OffsetDateTime,
) -> (Uuid, Uuid) {
    let id = Uuid::now_v7();
    let question = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO error_instances (id, user_id, pattern_id, skill, attempt_id, question_id, \
         question_number, part, test_id, section_id, question_type, mode, given, correct, cause, \
         occurred_at, created_at, updated_at) \
         SELECT $1, $2, $3, 'listening', $4, $5, 3, 1, $6, $7, lower($8), 'practice', \
                '\"ten\"'::jsonb, '[\"nine\"]'::jsonb, p.cause, $9, $9, $9 \
         FROM error_patterns p WHERE p.id = $3",
    )
    .bind(id)
    .bind(user)
    .bind(pattern)
    .bind(Uuid::now_v7())
    .bind(question)
    .bind(Uuid::now_v7())
    .bind(Uuid::from_u128(0x5ec7))
    .bind(code)
    .bind(at)
    .execute(&api.db.pool)
    .await
    .unwrap();
    (id, question)
}

async fn right(api: &Api, user: Uuid, code: &str, at: OffsetDateTime) -> Uuid {
    let question = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO correct_answers (attempt_id, question_id, user_id, skill, mode, code, \
         question_type, occurred_at) VALUES ($1, $2, $3, 'listening', 'practice', $4, lower($4), $5)",
    )
    .bind(Uuid::now_v7())
    .bind(question)
    .bind(user)
    .bind(code)
    .bind(at)
    .execute(&api.db.pool)
    .await
    .unwrap();
    question
}

fn midnight(at: OffsetDateTime) -> OffsetDateTime {
    at.replace_time(Time::MIDNIGHT)
}

async fn list(api: &Api, user: Uuid, query: &str) -> Value {
    let reply = api
        .get_as(user, &format!("/api/v1/error-patterns{query}"))
        .await;
    assert_eq!(reply.status, 200, "{query}: {}", reply.text());
    reply.json()
}

fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn status_of(api: &Api, pattern: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM error_patterns WHERE id = $1")
        .bind(pattern)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f09_r02_to_fix_lists_the_default_3_with_reasons() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let recent = api.now() - Duration::hours(1);
    let mut made = Vec::new();
    for count in 1..=6 {
        let code = format!("TYPE_{count}");
        let pattern = make_pattern(&api, user, &code, "NOT_HEARD", "new", None).await;
        for _ in 0..count {
            add_error(&api, user, pattern, &code, recent).await;
        }
        made.push(pattern);
    }
    // The only error of this one is disputed: it is in "all", not in "to fix".
    let quiet = make_pattern(&api, user, "TYPE_QUIET", "NOT_HEARD", "new", None).await;
    let (disputed, _) = add_error(&api, user, quiet, "TYPE_QUIET", recent).await;
    sqlx::query("UPDATE error_instances SET disputed_at = $2 WHERE id = $1")
        .bind(disputed)
        .bind(recent)
        .execute(&api.db.pool)
        .await
        .unwrap();

    let first = list(&api, user, "").await;
    let top: Vec<String> = [5, 4, 3].iter().map(|i| made[*i].to_string()).collect();
    assert_eq!(ids(&first), top);
    assert_eq!(first["has_more"], true);
    let head = &first["items"][0];
    assert_eq!(head["count_7d"], 6);
    assert_eq!(head["skill"], "listening");
    assert_eq!(head["status"], "new");
    assert_eq!(head["suggest_fixed"], false);
    assert_eq!(head["reasons"], json!(["REPEATED", "RECENT"]));
    assert!(head["priority"].as_i64().unwrap() > 0);
    assert_eq!(first["items"][2]["reasons"], json!(["REPEATED", "RECENT"]));
    let low = list(&api, user, "?limit=100").await;
    assert_eq!(ids(&low).len(), 6);
    assert_eq!(low["items"][5]["reasons"], json!(["RECENT"]));
    assert_eq!(ids(&list(&api, user, "?limit=5").await).len(), 5);
    assert_eq!(ids(&list(&api, user, "?tab=all&limit=100").await).len(), 7);
    assert_eq!(ids(&list(&api, user, "?tab=fixed").await).len(), 0);

    // Paging with a cursor: no duplicate, no gap.
    let mut seen = Vec::new();
    let mut cursor = String::new();
    for _ in 0..10 {
        let page = list(&api, user, &format!("?tab=all&limit=2{cursor}")).await;
        seen.extend(ids(&page));
        if page["has_more"] == false {
            assert_eq!(page["next_cursor"], Value::Null);
            break;
        }
        cursor = format!("&cursor={}", page["next_cursor"].as_str().unwrap());
    }
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(seen.len(), 7);
    assert_eq!(unique.len(), 7);
    assert_eq!(seen[6], quiet.to_string());

    for bad in ["?cursor=not-a-cursor", "?cursor="] {
        let reply = api
            .get_as(user, &format!("/api/v1/error-patterns{bad}"))
            .await;
        assert_eq!(reply.status, 400, "{bad}");
    }
    for bad in ["?limit=0", "?limit=101", "?tab=nope", "?skill=nope"] {
        let reply = api
            .get_as(user, &format!("/api/v1/error-patterns{bad}"))
            .await;
        assert_eq!(reply.status, 422, "{bad}");
    }
    assert_eq!(ids(&list(&api, user, "?skill=reading").await).len(), 0);
    assert_eq!(
        ids(&list(&api, user, "?skill=listening&limit=100").await).len(),
        6
    );
}

#[tokio::test]
async fn f09_r03_right_three_times_on_three_days_only_suggests() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let today = midnight(api.now());
    let started = today - Duration::days(10);
    let pattern = make_pattern(
        &api,
        user,
        "FORM_COMPLETION",
        "NOT_HEARD",
        "fixing",
        Some(started),
    )
    .await;
    add_error(
        &api,
        user,
        pattern,
        "FORM_COMPLETION",
        today - Duration::days(9),
    )
    .await;
    let day = |n: i64, hour: i64| today - Duration::days(n) + Duration::hours(hour);
    right(&api, user, "FORM_COMPLETION", day(5, 9)).await;
    right(&api, user, "FORM_COMPLETION", day(5, 10)).await;
    right(&api, user, "FORM_COMPLETION", day(4, 9)).await;
    let page = list(&api, user, "?tab=all").await;
    assert_eq!(page["items"][0]["suggest_fixed"], false);
    right(&api, user, "FORM_COMPLETION", day(3, 9)).await;
    let page = list(&api, user, "?tab=all").await;
    assert_eq!(page["items"][0]["suggest_fixed"], true);
    assert_eq!(page["items"][0]["status"], "fixing");
    let fixed_at: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT fixed_at FROM error_patterns WHERE id = $1")
            .bind(pattern)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(fixed_at, None);
}

#[tokio::test]
async fn f09_r03_two_right_answers_make_a_fixing_pattern_stable_and_no_more() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let today = midnight(api.now());
    let pattern = make_pattern(
        &api,
        user,
        "FORM_COMPLETION",
        "NEEDS_CHECK",
        "fixing",
        Some(today - Duration::days(10)),
    )
    .await;
    add_error(
        &api,
        user,
        pattern,
        "FORM_COMPLETION",
        today - Duration::days(9),
    )
    .await;
    right(&api, user, "FORM_COMPLETION", today - Duration::days(5)).await;
    // One right answer and the event of the attempt that holds the second: the pattern moves.
    let mut questions = vec![
        detail_question(1, true, json!("key"), &["key"]),
        detail_question(2, true, json!("key"), &["key"]),
    ];
    for question in &mut questions {
        question.kind = Some("form_completion".to_owned());
    }
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    assert_eq!(status_of(&api, pattern).await, "stable");
    // Many more right answers: it never goes further than stable.
    for n in 1..=5 {
        right(
            &api,
            user,
            "FORM_COMPLETION",
            today - Duration::days(4) + Duration::hours(n),
        )
        .await;
    }
    let detail = attempt_detail(
        user,
        Uuid::now_v7(),
        1,
        &[],
        vec![detail_question(1, true, json!("key"), &["key"])],
        api.now(),
    );
    api.receive(&detail, false).await;
    api.sweep().await;
    assert_eq!(status_of(&api, pattern).await, "stable");
}

#[tokio::test]
async fn f09_r11_the_same_question_does_not_count() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let today = midnight(api.now());
    let started = today - Duration::days(10);
    let pattern = make_pattern(
        &api,
        user,
        "FORM_COMPLETION",
        "NOT_HEARD",
        "fixing",
        Some(started),
    )
    .await;
    let (_, wrong_question) = add_error(
        &api,
        user,
        pattern,
        "FORM_COMPLETION",
        today - Duration::days(6),
    )
    .await;
    // The same question, right in a later attempt.
    sqlx::query(
        "INSERT INTO correct_answers (attempt_id, question_id, user_id, skill, mode, code, \
         question_type, occurred_at) VALUES ($1, $2, $3, 'listening', 'practice', \
         'FORM_COMPLETION', 'form_completion', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(wrong_question)
    .bind(user)
    .bind(today - Duration::days(4))
    .execute(&api.db.pool)
    .await
    .unwrap();
    // Right answers before the pattern started, and before its last error.
    right(&api, user, "FORM_COMPLETION", started - Duration::days(1)).await;
    right(&api, user, "FORM_COMPLETION", today - Duration::days(7)).await;
    // Another type does not count either.
    right(&api, user, "MAP_LABELLING", today - Duration::days(3)).await;
    // Two that do, on two days.
    right(&api, user, "FORM_COMPLETION", today - Duration::days(3)).await;
    right(&api, user, "FORM_COMPLETION", today - Duration::days(2)).await;
    let mut conn = api.db.pool.acquire().await.unwrap();
    let counted = learning::store::patterns::qualifying_rights(&mut conn, user, None)
        .await
        .unwrap();
    assert_eq!(counted.len(), 2);
    drop(conn);
    // A new counted error restarts the count.
    add_error(
        &api,
        user,
        pattern,
        "FORM_COMPLETION",
        today - Duration::days(1),
    )
    .await;
    let mut conn = api.db.pool.acquire().await.unwrap();
    let counted = learning::store::patterns::qualifying_rights(&mut conn, user, None)
        .await
        .unwrap();
    assert!(counted.is_empty());
}

#[tokio::test]
async fn f09_r07_only_the_learner_marks_fixed() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let pattern = make_pattern(
        &api,
        user,
        "FORM_COMPLETION",
        "NOT_HEARD",
        "stable",
        Some(api.now() - Duration::days(3)),
    )
    .await;
    add_error(
        &api,
        user,
        pattern,
        "FORM_COMPLETION",
        api.now() - Duration::days(5),
    )
    .await;
    let path = format!("/api/v1/error-patterns/{pattern}/status");

    let missing_key = api
        .post_as(user, &path, &json!({"status": "fixed"}), None)
        .await;
    assert_eq!(missing_key.status, 400);
    let bad = api
        .post_as(user, &path, &json!({"status": "done"}), Some(&key()))
        .await;
    assert_eq!(bad.status, 422);
    let empty = api.post_as(user, &path, &json!({}), Some(&key())).await;
    assert_eq!(empty.status, 422);
    let extra = api
        .post_as(
            user,
            &path,
            &json!({"status": "fixed", "x": 1}),
            Some(&key()),
        )
        .await;
    assert_eq!(extra.status, 422);
    assert_eq!(status_of(&api, pattern).await, "stable");

    // "reopen" needs a fixed pattern.
    let early = api
        .post_as(user, &path, &json!({"status": "reopen"}), Some(&key()))
        .await;
    assert_eq!(
        (early.status, early.code().as_str()),
        (409, "INVALID_STATUS_CHANGE")
    );

    let fixed_key = key();
    let fixed = api
        .post_as(user, &path, &json!({"status": "fixed"}), Some(&fixed_key))
        .await;
    assert_eq!(fixed.status, 200, "{}", fixed.text());
    assert_eq!(fixed.json()["status"], "fixed");
    assert_eq!(fixed.json()["id"], pattern.to_string());
    let fixed_at: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT fixed_at FROM error_patterns WHERE id = $1")
            .bind(pattern)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert!(fixed_at.is_some());
    // The same key again: the stored answer.
    let again = api
        .post_as(user, &path, &json!({"status": "fixed"}), Some(&fixed_key))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.header("idempotent-replayed").as_deref(), Some("true"));
    // A new key: the pattern is already fixed.
    let twice = api
        .post_as(user, &path, &json!({"status": "fixed"}), Some(&key()))
        .await;
    assert_eq!(
        (twice.status, twice.code().as_str()),
        (409, "INVALID_STATUS_CHANGE")
    );
    let fixed_list = list(&api, user, "?tab=fixed").await;
    assert_eq!(ids(&fixed_list), [pattern.to_string()]);

    let reopened = api
        .post_as(user, &path, &json!({"status": "reopen"}), Some(&key()))
        .await;
    assert_eq!(reopened.status, 200);
    assert_eq!(reopened.json()["status"], "fixing");
    let row: (Option<OffsetDateTime>, Option<OffsetDateTime>) =
        sqlx::query_as("SELECT fixed_at, fix_started_at FROM error_patterns WHERE id = $1")
            .bind(pattern)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(row.0, None);
    assert!(
        row.1
            .is_some_and(|at| (api.now() - at).abs() < Duration::seconds(1))
    );

    let new_pattern = make_pattern(&api, user, "MAP_LABELLING", "NOT_HEARD", "new", None).await;
    let reopen_new = api
        .post_as(
            user,
            &format!("/api/v1/error-patterns/{new_pattern}/status"),
            &json!({"status": "reopen"}),
            Some(&key()),
        )
        .await;
    assert_eq!(reopen_new.status, 409);
    // From any other status the learner can close it.
    let close_new = api
        .post_as(
            user,
            &format!("/api/v1/error-patterns/{new_pattern}/status"),
            &json!({"status": "fixed"}),
            Some(&key()),
        )
        .await;
    assert_eq!(close_new.status, 200);
}

#[test]
fn f09_r07_no_code_but_the_status_call_sets_a_pattern_fixed() {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                if text.contains("status = 'fixed'") {
                    found.push(path.display().to_string());
                }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    walk(&root, &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("store/patterns.rs"), "{found:?}");
}

#[tokio::test]
async fn f09_r07_a_new_error_after_stable_or_fixed_is_a_relapse() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let old = api.now() - Duration::days(5);
    let stable = make_pattern(
        &api,
        user,
        "FORM_COMPLETION",
        "NEEDS_CHECK",
        "stable",
        Some(old),
    )
    .await;
    add_error(&api, user, stable, "FORM_COMPLETION", old).await;
    let other = make_pattern(&api, user, "MAP_LABELLING", "NEEDS_CHECK", "new", None).await;
    add_error(
        &api,
        user,
        other,
        "MAP_LABELLING",
        api.now() - Duration::hours(2),
    )
    .await;
    // One new wrong answer of the type of the stable pattern.
    let mut wrong = vec![detail_question(1, false, json!("x"), &["key"])];
    wrong[0].kind = Some("form_completion".to_owned());
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], wrong, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    assert_eq!(status_of(&api, stable).await, "relapsed");
    let page = list(&api, user, "").await;
    assert_eq!(ids(&page)[0], stable.to_string());
    let reasons = page["items"][0]["reasons"].as_array().unwrap();
    assert!(reasons.contains(&json!("RELAPSED")));
    assert_eq!(page["items"][0]["status"], "relapsed");

    // After "fixed" the same happens.
    let status = format!("/api/v1/error-patterns/{stable}/status");
    api.post_as(user, &status, &json!({"status": "fixed"}), Some(&key()))
        .await;
    let mut again = vec![detail_question(1, false, json!("y"), &["key"])];
    again[0].kind = Some("form_completion".to_owned());
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], again, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    assert_eq!(status_of(&api, stable).await, "relapsed");

    // A pattern that is being fixed stays so after a new error, and its count starts again.
    let fixing = make_pattern(
        &api,
        user,
        "SENTENCE_COMPLETION",
        "NEEDS_CHECK",
        "fixing",
        Some(old),
    )
    .await;
    add_error(&api, user, fixing, "SENTENCE_COMPLETION", old).await;
    right(
        &api,
        user,
        "SENTENCE_COMPLETION",
        api.now() - Duration::days(2),
    )
    .await;
    let mut third = vec![detail_question(1, false, json!("z"), &["key"])];
    third[0].kind = Some("sentence_completion".to_owned());
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], third, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    assert_eq!(status_of(&api, fixing).await, "fixing");
    let mut conn = api.db.pool.acquire().await.unwrap();
    let counted = learning::store::patterns::qualifying_rights(
        &mut conn,
        user,
        Some(("listening", "SENTENCE_COMPLETION")),
    )
    .await
    .unwrap();
    assert!(counted.is_empty());
}

#[tokio::test]
async fn f09_r01_patch_error_changes_cause_and_moves_the_pattern() {
    let api = Api::new().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let old = make_pattern(&api, user, "FORM_COMPLETION", "NEEDS_CHECK", "new", None).await;
    let (error, _) = add_error(
        &api,
        user,
        old,
        "FORM_COMPLETION",
        api.now() - Duration::hours(1),
    )
    .await;
    let path = format!("/api/v1/errors/{error}");

    let fixed = api
        .patch_as(user, &path, &json!({"cause": "CARELESS"}), Some(&key()))
        .await;
    assert_eq!(fixed.status, 200, "{}", fixed.text());
    let body = fixed.json();
    assert_eq!(body["cause"], "CARELESS");
    assert_eq!(body["cause_by"], "user");
    assert_eq!(body["given"], "ten");
    assert_ne!(body["pattern_id"], old.to_string());
    let moved: Uuid = sqlx::query_scalar("SELECT pattern_id FROM error_instances WHERE id = $1")
        .bind(error)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let cause: String = sqlx::query_scalar("SELECT cause FROM error_patterns WHERE id = $1")
        .bind(moved)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(cause, "CARELESS");
    // The old pattern keeps its row.
    assert_eq!(status_of(&api, old).await, "new");
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE pattern_id IS NOT NULL")
            .await,
        1
    );

    // A cause of another skill, an unknown cause, an unknown code, an empty body.
    for (body, field, code) in [
        (json!({"cause": "NOPE"}), "cause", "INVALID_CAUSE"),
        (
            json!({"cause": "WRONG_COMPLETION_STRATEGY_X"}),
            "cause",
            "INVALID_CAUSE",
        ),
        (json!({"code": "ZZZ-01"}), "code", "INVALID_CODE"),
    ] {
        let reply = api.patch_as(user, &path, &body, Some(&key())).await;
        assert_eq!(reply.status, 422, "{body}");
        let errors = &reply.json()["errors"];
        assert_eq!(errors[0]["field"], field);
        assert_eq!(errors[0]["code"], code);
    }
    let empty = api.patch_as(user, &path, &json!({}), Some(&key())).await;
    assert_eq!(empty.status, 422);
    let unknown = api
        .patch_as(
            user,
            &path,
            &json!({"cause": "CARELESS", "x": 1}),
            Some(&key()),
        )
        .await;
    assert_eq!(unknown.status, 422);
    let no_key = api
        .patch_as(user, &path, &json!({"cause": "CARELESS"}), None)
        .await;
    assert_eq!(no_key.status, 400);

    // The code is stored and the pattern stays where it is.
    let coded = api
        .patch_as(user, &path, &json!({"code": "ART-01"}), Some(&key()))
        .await;
    assert_eq!(coded.status, 200, "{}", coded.text());
    assert_eq!(coded.json()["code"], "ART-01");
    assert_eq!(coded.json()["cause"], "CARELESS");
    let still: Uuid = sqlx::query_scalar("SELECT pattern_id FROM error_instances WHERE id = $1")
        .bind(error)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(still, moved);

    // B's call on A's error is the same as an error that does not exist.
    let theirs = api
        .patch_as(other, &path, &json!({"cause": "NOT_HEARD"}), Some(&key()))
        .await;
    let nobody = api
        .patch_as(
            other,
            &format!("/api/v1/errors/{}", Uuid::now_v7()),
            &json!({"cause": "NOT_HEARD"}),
            Some(&key()),
        )
        .await;
    assert_eq!((theirs.status, nobody.status), (404, 404));
    assert_eq!(theirs.code(), nobody.code());
    let cause_now: String = sqlx::query_scalar("SELECT cause FROM error_instances WHERE id = $1")
        .bind(error)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(cause_now, "CARELESS");
}

#[tokio::test]
async fn f09_r04_pattern_detail_hides_answers_during_an_exam() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let pattern = make_pattern(&api, user, "FORM_COMPLETION", "NOT_HEARD", "new", None).await;
    let locked_section = Uuid::from_u128(0x5ec7);
    let free_section = Uuid::from_u128(0xf4ee);
    let mut errors = Vec::new();
    for n in 0..5 {
        let (id, _) = add_error(
            &api,
            user,
            pattern,
            "FORM_COMPLETION",
            api.now() - Duration::minutes(n),
        )
        .await;
        errors.push(id);
    }
    sqlx::query("UPDATE error_instances SET section_id = $1 WHERE id = $2")
        .bind(free_section)
        .bind(errors[4])
        .execute(&api.db.pool)
        .await
        .unwrap();
    let path = format!("/api/v1/error-patterns/{pattern}");

    let open = api.get_as(user, &path).await;
    assert_eq!(open.status, 200);
    let body = open.json();
    assert_eq!(body["pattern"]["id"], pattern.to_string());
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    assert!(
        items
            .iter()
            .all(|item| item["given"] == "ten" && item["answers_locked"] == false)
    );
    // Newest first.
    assert_eq!(items[0]["id"], errors[0].to_string());

    api.practice.open_exam(&[locked_section]);
    api.clock.advance(10);
    let before = api.practice.calls();
    let closed = api.get_as(user, &path).await.json();
    let items = closed["items"].as_array().unwrap();
    for item in &items[..4] {
        assert_eq!(item["answers_locked"], true);
        assert!(item.get("given").is_none() && item.get("correct").is_none());
    }
    assert_eq!(items[4]["answers_locked"], false);
    assert_eq!(items[4]["given"], "ten");
    assert_eq!(api.practice.calls() - before, 1);

    // Pages by cursor, newest first, no duplicate.
    api.practice.answer(Ok(learning::practice::ActiveExam {
        attempt_id: None,
        section_ids: Vec::new(),
    }));
    api.clock.advance(10);
    let first = api.get_as(user, &format!("{path}?limit=2")).await.json();
    assert_eq!(first["has_more"], true);
    let cursor = first["next_cursor"].as_str().unwrap().to_owned();
    let second = api
        .get_as(user, &format!("{path}?limit=2&cursor={cursor}"))
        .await
        .json();
    let third_cursor = second["next_cursor"].as_str().unwrap().to_owned();
    let third = api
        .get_as(user, &format!("{path}?limit=2&cursor={third_cursor}"))
        .await
        .json();
    let seen: Vec<String> = [first, second, third]
        .iter()
        .flat_map(|page| page["items"].as_array().unwrap().clone())
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    let expected: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(seen, expected);
    let bad = api.get_as(user, &format!("{path}?cursor=nope")).await;
    assert_eq!(bad.status, 400);
}

#[tokio::test]
async fn f09_r01_user_a_cannot_reach_user_b_patterns() {
    let api = Api::new().await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let pattern = make_pattern(&api, a, "FORM_COMPLETION", "NOT_HEARD", "new", None).await;
    add_error(
        &api,
        a,
        pattern,
        "FORM_COMPLETION",
        api.now() - Duration::hours(1),
    )
    .await;
    let detail = api
        .get_as(b, &format!("/api/v1/error-patterns/{pattern}"))
        .await;
    let nobody = api
        .get_as(b, &format!("/api/v1/error-patterns/{}", Uuid::now_v7()))
        .await;
    assert_eq!((detail.status, nobody.status), (404, 404));
    assert_eq!(detail.code(), nobody.code());
    let status = api
        .post_as(
            b,
            &format!("/api/v1/error-patterns/{pattern}/status"),
            &json!({"status": "fixed"}),
            Some(&key()),
        )
        .await;
    assert_eq!(status.status, 404);
    assert_eq!(status_of(&api, pattern).await, "new");
    assert_eq!(ids(&list(&api, b, "?tab=all").await).len(), 0);
    assert_eq!(ids(&list(&api, a, "?tab=all").await).len(), 1);
    let not_an_id = api.get_as(a, "/api/v1/error-patterns/not-an-id").await;
    assert_eq!(not_an_id.status, 404);
}

#[tokio::test]
async fn f09_r02_the_weakest_skill_is_named_only_with_two_skills_that_have_a_band() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let pattern = make_pattern(&api, user, "FORM_COMPLETION", "NOT_HEARD", "new", None).await;
    add_error(
        &api,
        user,
        pattern,
        "FORM_COMPLETION",
        api.now() - Duration::hours(1),
    )
    .await;
    let base = list(&api, user, "").await["items"][0]["priority"]
        .as_i64()
        .unwrap();
    for (skill, band) in [("listening", 5.5_f64), ("reading", 7.0_f64)] {
        sqlx::query(
            "INSERT INTO graded_events (event_id, kind, attempt_id, user_id, grade_version, \
             skill, mode, section_ids, raw, band, flags, wrong_question_ids, occurred_at, \
             received_at) VALUES ($1, 'graded', $2, $3, 1, $4, 'exam', ARRAY[]::uuid[], 20, $5::float8, \
             ARRAY[]::text[], ARRAY[]::uuid[], $6, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(user)
        .bind(skill)
        .bind(band)
        .bind(api.now() - Duration::days(2))
        .execute(&api.db.pool)
        .await
        .unwrap();
    }
    let page = list(&api, user, "").await;
    let item = &page["items"][0];
    assert!(
        item["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("WEAKEST_SKILL"))
    );
    let boosted = item["priority"].as_i64().unwrap();
    assert!((boosted - base * 13 / 10).abs() <= 2, "{base} -> {boosted}");
}

#[test]
fn f10_every_route_of_the_contract_is_served_but_the_health_check() {
    // Vocabulary calls (T-3-xx) are in the contract before they are served; nothing else may wait.
    let waiting: Vec<_> = learning::api::NOT_YET_SERVED
        .iter()
        .filter(|(_, task)| !task.starts_with("T-3-"))
        .collect();
    assert_eq!(waiting, [&("/health", "common")]);
}

#[test]
fn f09_r01_the_new_migrations_pass_the_lint() {
    use common::db::{Service, lint};
    let files = [
        (
            "20261221000001_learning_apply.sql",
            include_str!("../migrations/20261221000001_learning_apply.sql"),
        ),
        (
            "20261221000002_learning_idempotency.sql",
            include_str!("../migrations/20261221000002_learning_idempotency.sql"),
        ),
        (
            "20261221000003_learning_listening_level.sql",
            include_str!("../migrations/20261221000003_learning_listening_level.sql"),
        ),
    ];
    for (name, sql) in files {
        assert_eq!(
            lint::check_contents(Service::Learning, name, sql),
            vec![],
            "{name}"
        );
        assert_eq!(lint::check_file_name(name), Ok(()), "{name}");
    }
}
