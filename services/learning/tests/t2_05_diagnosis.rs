//! The diagnosis of wrong answers: queue, prompt, suggestion and save (F03-R06, F03-R10,
//! F03-R11, F03-R19, F03-R22).

#![cfg(test)]

use crate::support;

use learning::practice::{AttemptDetail, DetailError, DetailGroup, DetailQuestion, Evidence};
use serde_json::{Value, json};
use support::{Api, attempt_detail, detail_question, questions};
use uuid::Uuid;

fn key() -> String {
    Uuid::now_v7().to_string()
}

async fn graded(api: &Api, user: Uuid, detail: &AttemptDetail) {
    api.receive(detail, false).await;
    api.sweep().await;
    api.clock.advance(1);
    let _ = user;
}

fn with_evidence(mut question: DetailQuestion, text: &str) -> DetailQuestion {
    question.evidence = Some(Evidence {
        text: text.to_owned(),
        start_ms: Some(12_400),
        end_ms: Some(15_100),
    });
    question
}

fn base_body(final_cause: &str) -> Value {
    json!({
        "op_id": Uuid::now_v7(),
        "user_answer": null,
        "replays": 0,
        "speed": 1.0,
        "keyword_checks": [],
        "blank_reason": null,
        "guessed": false,
        "final_cause": final_cause,
        "duration_ms": 41_000,
    })
}

fn facts(replays: u32, checks: &Value, user_answer: Value) -> Value {
    json!({
        "user_answer": user_answer,
        "replays": replays,
        "speed": 1.0,
        "keyword_checks": checks,
        "blank_reason": null,
        "guessed": false,
    })
}

fn url(detail: &AttemptDetail, question: usize) -> String {
    format!(
        "/api/v1/attempts/{}/diagnoses/{}",
        detail.attempt_id, detail.questions[question].question_id
    )
}

#[tokio::test]
async fn f03_r06_22_wrong_queue_5_and_17_remain() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut list = questions(40, 22);
    // Question 9 is a spelling slip of an old, relapsed pattern.
    list[8] = detail_question(9, false, json!("libary"), &["library"]);
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], list, api.now());
    graded(&api, user, &detail).await;
    sqlx::query("UPDATE error_patterns SET status = 'relapsed' WHERE cause = 'SPELLING'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let path = format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id);
    let body = api.get_as(user, &path).await.json();
    assert_eq!(body["limit"], 5);
    assert_eq!(body["remaining"], 17);
    let numbers: Vec<i64> = body["queue"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["number"].as_i64())
        .collect();
    assert_eq!(numbers, [9, 1, 2, 3, 4]);
    assert_eq!(body["queue"][0]["reasons"][0], "RELAPSED");
    assert_eq!(body["queue"][1]["state"], "pending");
    assert_eq!(body["queue"][1]["question_type"], "form_completion");
    assert_eq!(body["queue"][1]["reasons"], json!(["REPEATED_PATTERN"]));
    assert_eq!(body["queue"][1]["pair_question_id"], Value::Null);
    let all = api.get_as(user, &format!("{path}?limit=40")).await.json();
    assert_eq!(all["queue"].as_array().unwrap().len(), 22);
    assert_eq!(all["remaining"], 0);
    for bad in ["0", "41", "x"] {
        let reply = api.get_as(user, &format!("{path}?limit={bad}")).await;
        assert_eq!(reply.status, 422, "{bad}");
    }
}

#[tokio::test]
async fn f03_r06_a_pair_is_diagnosed_once() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut list = questions(6, 0);
    let group = Uuid::now_v7();
    for number in [1, 3, 4] {
        let index = usize::try_from(number - 1).unwrap();
        list[index] = detail_question(number, false, json!("A"), &["C"]);
        list[index].kind = Some("multiple_choice_many".to_owned());
    }
    for number in [3, 4] {
        list[usize::try_from(number - 1).unwrap()].group = Some(DetailGroup {
            id: group,
            questions: vec![3, 4],
        });
    }
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], list, api.now());
    graded(&api, user, &detail).await;
    let path = format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id);
    let body = api.get_as(user, &path).await.json();
    let queue = body["queue"].as_array().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(body["remaining"], 0);
    assert_eq!(queue[1]["number"], 3);
    assert_eq!(
        queue[1]["pair_question_id"],
        json!(detail.questions[3].question_id)
    );
    // A pair counts once towards the limit.
    let one = api.get_as(user, &format!("{path}?limit=2")).await.json();
    assert_eq!(one["remaining"], 0);
    // The prompt of the pair names the other question.
    let prompt = api.get_as(user, &url(&detail, 2)).await.json();
    assert_eq!(
        prompt["pair_question_ids"],
        json!([detail.questions[3].question_id])
    );
    // Saving it writes one row with two ids and updates both instances.
    let saved = api
        .post_as(user, &url(&detail, 2), &base_body("CARELESS"), Some(&key()))
        .await;
    assert_eq!(saved.status, 201, "{}", saved.text());
    assert_eq!(saved.json()["question_ids"].as_array().unwrap().len(), 2);
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 1);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE cause = 'CARELESS' AND cause_by = 'user'")
            .await,
        2
    );
    let after = api.get_as(user, &path).await.json();
    let first = after["queue"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["number"] == 3)
        .unwrap();
    assert_eq!(first["state"], "done");
}

#[tokio::test]
async fn f03_r06_not_graded_and_other_users_attempt() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(5, 2), api.now());
    let path = format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id);
    // practice knows the grade, the event has not arrived.
    api.practice.serve_detail(detail.clone());
    let early = api.get_as(user, &path).await;
    assert_eq!((early.status, early.code().as_str()), (409, "NOT_GRADED"));
    // practice has no grade.
    let ungraded = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(5, 2), api.now());
    api.practice
        .fail_detail(ungraded.attempt_id, 1, DetailError::NotGraded);
    let reply = api
        .get_as(
            user,
            &format!("/api/v1/attempts/{}/diagnoses", ungraded.attempt_id),
        )
        .await;
    assert_eq!((reply.status, reply.code().as_str()), (409, "NOT_GRADED"));
    // practice says it is not found.
    let ghost = Uuid::now_v7();
    api.practice.fail_detail(ghost, 1, DetailError::NotFound);
    let reply = api
        .get_as(user, &format!("/api/v1/attempts/{ghost}/diagnoses"))
        .await;
    assert_eq!(reply.status, 404);
    // Graded for A; B asks.
    api.receive(&detail, false).await;
    api.sweep().await;
    let other = api.get_as(Uuid::now_v7(), &path).await;
    assert_eq!(other.status, 404);
    assert_eq!(other.code(), reply.code());
    // practice cannot answer.
    let down = Uuid::now_v7();
    api.practice.fail_detail(down, 1, DetailError::Unavailable);
    let reply = api
        .get_as(user, &format!("/api/v1/attempts/{down}/diagnoses"))
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after").as_deref(), Some("5"));
    // Not an id.
    assert_eq!(
        api.get_as(user, "/api/v1/attempts/nope/diagnoses")
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn f03_r22_prompt_has_evidence_keywords_and_first_suggestion() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let list = vec![
        with_evidence(
            detail_question(1, false, json!("ten"), &["nine"]),
            "The library opens at nine on weekdays",
        ),
        detail_question(2, false, json!("x"), &["key"]),
        detail_question(3, true, json!("key"), &["key"]),
    ];
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], list, api.now());
    graded(&api, user, &detail).await;
    let prompt = api.get_as(user, &url(&detail, 0)).await;
    assert_eq!(prompt.status, 200, "{}", prompt.text());
    let body = prompt.json();
    assert_eq!(body["has_evidence"], true);
    assert_eq!(
        body["evidence"]["text"],
        "The library opens at nine on weekdays"
    );
    assert_eq!(body["evidence"]["start_ms"], 12_400);
    assert_eq!(body["evidence"]["part"], 1);
    let words: Vec<&str> = body["keywords"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|word| word["word"].as_str())
        .collect();
    assert_eq!(words, ["library", "opens", "weekdays"]);
    assert_eq!(body["pair_question_ids"], json!([]));
    assert_eq!(body["question_type"], "form_completion");
    assert!(body["first_suggestion"]["excluded"].is_null());
    assert!(body.get("saved").is_none());
    // No evidence: no keywords, no evidence member.
    let plain = api.get_as(user, &url(&detail, 1)).await.json();
    assert_eq!(plain["has_evidence"], false);
    assert!(plain.get("evidence").is_none());
    assert_eq!(plain["keywords"], json!([]));
    // A question answered right is not diagnosed; one that is not in the attempt is unknown.
    let right = api.get_as(user, &url(&detail, 2)).await;
    assert_eq!(right.status, 422);
    assert_eq!(right.json()["errors"][0]["code"], "NOT_A_WRONG_ANSWER");
    let unknown = api
        .get_as(
            user,
            &format!(
                "/api/v1/attempts/{}/diagnoses/{}",
                detail.attempt_id,
                Uuid::now_v7()
            ),
        )
        .await;
    assert_eq!(unknown.status, 404);
}

#[tokio::test]
async fn f02_r18_prompt_and_suggestion_are_locked_during_an_exam() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let list = vec![with_evidence(
        detail_question(1, false, json!("ten"), &["nine"]),
        "The library opens at nine on weekdays",
    )];
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], list, api.now());
    graded(&api, user, &detail).await;
    api.practice.open_exam(&[detail.section_id]);
    let queue = format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id);
    let prompt = api.get_as(user, &url(&detail, 0)).await;
    assert_eq!(
        (prompt.status, prompt.code().as_str()),
        (409, "EXAM_IN_PROGRESS")
    );
    assert!(!prompt.text().contains("library"));
    let suggestion = api
        .post_as(
            user,
            &format!("{}/suggestion", url(&detail, 0)),
            &facts(0, &json!([]), Value::Null),
            Some(&key()),
        )
        .await;
    assert_eq!(
        (suggestion.status, suggestion.code().as_str()),
        (409, "EXAM_IN_PROGRESS")
    );
    // The queue and the save have no transcript text and are not locked.
    assert_eq!(api.get_as(user, &queue).await.status, 200);
    let saved = api
        .post_as(user, &url(&detail, 0), &base_body("CARELESS"), Some(&key()))
        .await;
    assert_eq!(saved.status, 201);
}

#[tokio::test]
async fn f03_r22_suggestion_follows_the_rules_and_stores_nothing() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let list = vec![with_evidence(
        detail_question(1, false, json!("ten"), &["nine"]),
        "The library opens at nine on weekdays",
    )];
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], list, api.now());
    graded(&api, user, &detail).await;
    let path = format!("{}/suggestion", url(&detail, 0));
    let unknown = json!([{"word": "library", "known": false}]);
    let known = json!([{"word": "library", "known": true}, {"word": "opens", "known": true}]);
    let outbox = api.db.count("SELECT count(*) FROM outbox_events").await;
    let cases = [
        (facts(0, &unknown, Value::Null), Some("UNKNOWN_WORD")),
        (facts(2, &known, json!("wrong")), Some("NOT_HEARD")),
        (facts(1, &known, json!("Nine ")), Some("TOO_FAST")),
        (facts(0, &json!([]), Value::Null), None),
    ];
    for (body, want) in cases {
        let reply = api.post_as(user, &path, &body, Some(&key())).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        let got = reply.json();
        assert_eq!(got["suggestion"]["cause"].as_str(), want, "{body}");
        assert_eq!(got["excluded"], Value::Null);
    }
    let mut guessed = facts(0, &json!([]), Value::Null);
    guessed["guessed"] = json!(true);
    let reply = api
        .post_as(user, &path, &guessed, Some(&key()))
        .await
        .json();
    assert_eq!(reply["excluded"], "GUESSED");
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 0);
    assert_eq!(
        api.db.count("SELECT count(*) FROM outbox_events").await,
        outbox
    );
    // Checks on the body.
    let mut bad = facts(51, &json!([]), Value::Null);
    assert_eq!(
        api.post_as(user, &path, &bad, Some(&key())).await.status,
        422
    );
    bad = facts(0, &json!([]), Value::Null);
    bad["speed"] = json!(0.4);
    assert_eq!(
        api.post_as(user, &path, &bad, Some(&key())).await.status,
        422
    );
    bad = facts(0, &json!([]), Value::Null);
    bad["extra"] = json!(1);
    assert_eq!(
        api.post_as(user, &path, &bad, Some(&key())).await.status,
        422
    );
    assert_eq!(api.post_as(user, &path, &guessed, None).await.status, 400);
}

#[tokio::test]
async fn f03_r11_save_keeps_both_causes_and_the_server_computes_the_suggestion() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let list = vec![
        with_evidence(
            detail_question(1, false, json!("libary"), &["library"]),
            "The library opens at nine on weekdays",
        ),
        detail_question(2, false, json!("x"), &["key"]),
    ];
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], list, api.now());
    graded(&api, user, &detail).await;
    let mut with_system = base_body("TRAP");
    with_system["system_cause"] = json!("SPELLING");
    let refused = api
        .post_as(user, &url(&detail, 0), &with_system, Some(&key()))
        .await;
    assert_eq!(refused.status, 422);
    let mut body = base_body("TRAP");
    body["fix"] = json!({"kind": "dictation", "state": "now"});
    body["keyword_checks"] = json!([{"word": "library", "known": true}]);
    let saved = api
        .post_as(user, &url(&detail, 0), &body, Some(&key()))
        .await;
    assert_eq!(saved.status, 201, "{}", saved.text());
    let stored = saved.json();
    assert_eq!(stored["system_cause"], "SPELLING");
    assert_eq!(stored["final_cause"], "TRAP");
    assert!(stored.get("op_id").is_none());
    assert_eq!(stored["fix"], json!({"kind": "dictation", "state": "now"}));
    let row: (Option<String>, Option<String>, String, Option<String>) = sqlx::query_as(
        "SELECT cause, suggested_cause, cause_by, system_cause FROM error_instances i, \
         diagnoses d WHERE i.question_id = $1 AND d.user_id = i.user_id",
    )
    .bind(detail.questions[0].question_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            Some("TRAP".to_owned()),
            Some("SPELLING".to_owned()),
            "user".to_owned(),
            Some("SPELLING".to_owned())
        )
    );
    let patterns: Vec<(String, String)> =
        sqlx::query_as("SELECT cause, status FROM error_patterns ORDER BY cause")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(
        patterns,
        [
            ("NEEDS_CHECK".to_owned(), "new".to_owned()),
            ("SPELLING".to_owned(), "new".to_owned()),
            ("TRAP".to_owned(), "fixing".to_owned())
        ]
    );
    let moved: Option<String> = sqlx::query_scalar(
        "SELECT p.cause FROM error_instances i JOIN error_patterns p ON p.id = i.pattern_id \
         WHERE i.question_id = $1",
    )
    .bind(detail.questions[0].question_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(moved.as_deref(), Some("TRAP"));
}

#[tokio::test]
async fn f03_r11_save_is_idempotent() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(3, 2), api.now());
    graded(&api, user, &detail).await;
    let body = base_body("NOT_HEARD");
    let same_key = key();
    let first = api
        .post_as(user, &url(&detail, 0), &body, Some(&same_key))
        .await;
    assert_eq!(first.status, 201);
    // The same key and body: the stored answer.
    let repeat = api
        .post_as(user, &url(&detail, 0), &body, Some(&same_key))
        .await;
    assert_eq!(
        (
            repeat.status,
            repeat.header("idempotent-replayed").as_deref()
        ),
        (201, Some("true"))
    );
    assert_eq!(repeat.json(), first.json());
    // Another key, the same op id: 200 and the stored body.
    let again = api
        .post_as(user, &url(&detail, 0), &body, Some(&key()))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.header("idempotent-replayed").as_deref(), Some("true"));
    assert_eq!(again.json()["id"], first.json()["id"]);
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 1);
    // The same key with another body.
    let mut other = body.clone();
    other["replays"] = json!(3);
    let mismatch = api
        .post_as(user, &url(&detail, 0), &other, Some(&same_key))
        .await;
    assert_eq!(
        (mismatch.status, mismatch.code().as_str()),
        (422, "IDEMPOTENCY_MISMATCH")
    );
    // The op id of this question used for another question.
    let wrong_question = api
        .post_as(user, &url(&detail, 1), &body, Some(&key()))
        .await;
    assert_eq!(wrong_question.status, 422);
    // A new op id for the same question is a second row; the prompt shows the newer one.
    let second = api
        .post_as(user, &url(&detail, 0), &base_body("CARELESS"), Some(&key()))
        .await;
    assert_eq!(second.status, 201);
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 2);
    let prompt = api.get_as(user, &url(&detail, 0)).await.json();
    assert_eq!(prompt["saved"]["id"], second.json()["id"]);
    assert_eq!(prompt["saved"]["final_cause"], "CARELESS");
    // Keys of one learner never meet those of another.
    let other_user = Uuid::now_v7();
    let foreign = api
        .post_as(other_user, &url(&detail, 0), &body, Some(&same_key))
        .await;
    assert_eq!(foreign.status, 404);
}

#[tokio::test]
async fn f03_r10_save_validation() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(3, 2), api.now());
    graded(&api, user, &detail).await;
    let long = "a".repeat(201);
    let mut cases: Vec<(&str, Value, &str)> = Vec::new();
    for cause in ["PRONUNCIATION", "ZZZ", ""] {
        cases.push(("final_cause", base_body(cause), "INVALID_CAUSE"));
    }
    let mut body = base_body("TRAP");
    body["replays"] = json!(51);
    cases.push(("replays", body, "INVALID"));
    let mut body = base_body("TRAP");
    body["speed"] = json!(0.4);
    cases.push(("speed", body, "INVALID"));
    let mut body = base_body("TRAP");
    body["keyword_checks"] = json!([
        {"word": "a", "known": true}, {"word": "b", "known": true},
        {"word": "c", "known": true}, {"word": "d", "known": true}
    ]);
    cases.push(("keyword_checks", body, "INVALID"));
    let mut body = base_body("TRAP");
    body["user_answer"] = json!(long);
    cases.push(("user_answer", body, "INVALID"));
    let mut body = base_body("TRAP");
    body["blank_reason"] = json!("LAZY");
    cases.push(("blank_reason", body, "INVALID_BLANK_REASON"));
    let mut body = base_body("TRAP");
    body["fix"] = json!({"kind": "dictation", "state": "never"});
    cases.push(("fix", body, "INVALID"));
    for (field, body, code) in cases {
        let reply = api
            .post_as(user, &url(&detail, 0), &body, Some(&key()))
            .await;
        assert_eq!(reply.status, 422, "{field}");
        let errors = reply.json()["errors"].clone();
        assert!(
            errors
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["field"] == field && e["code"] == code),
            "{field}: {errors}"
        );
    }
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 0);
    // A question that was answered right.
    let right = api
        .post_as(user, &url(&detail, 2), &base_body("TRAP"), Some(&key()))
        .await;
    assert_eq!(right.status, 422);
    assert_eq!(right.json()["errors"][0]["code"], "NOT_A_WRONG_ANSWER");
    // A rejected save forgets the key: the same key works once the body is right.
    let same = key();
    let mut bad = base_body("TRAP");
    bad["replays"] = json!(60);
    assert_eq!(
        api.post_as(user, &url(&detail, 0), &bad, Some(&same))
            .await
            .status,
        422
    );
    let good = base_body("TRAP");
    assert_eq!(
        api.post_as(user, &url(&detail, 0), &good, Some(&same))
            .await
            .status,
        201
    );
}

#[tokio::test]
async fn f09_r05_a_guess_is_not_an_error() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(3, 2), api.now());
    graded(&api, user, &detail).await;
    let mut body = base_body("CARELESS");
    body["guessed"] = json!(true);
    let saved = api
        .post_as(user, &url(&detail, 0), &body, Some(&key()))
        .await;
    assert_eq!(saved.status, 201);
    let row: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT excluded_reason, cause FROM error_instances WHERE question_id = $1")
            .bind(detail.questions[0].question_id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(row, (Some("GUESSED".to_owned()), None));
    let queue = api
        .get_as(
            user,
            &format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id),
        )
        .await
        .json();
    assert_eq!(queue["queue"].as_array().unwrap().len(), 1);
    let stats = api.get_as(user, "/api/v1/errors/stats").await.json();
    assert_eq!(stats["totals"]["wrong"], 1);
}

#[tokio::test]
async fn f03_r19_save_is_one_transaction() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions(3, 2), api.now());
    graded(&api, user, &detail).await;
    sqlx::query(
        "CREATE FUNCTION fail_on_user_cause() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN IF NEW.cause_by = 'user' THEN RAISE EXCEPTION 'injected'; END IF; RETURN NEW; END $$",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER fail_on_user_cause BEFORE UPDATE ON error_instances \
         FOR EACH ROW EXECUTE FUNCTION fail_on_user_cause()",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    let before: Vec<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, cause FROM error_instances ORDER BY id")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    let key = key();
    let reply = api
        .post_as(user, &url(&detail, 0), &base_body("TRAP"), Some(&key))
        .await;
    assert_eq!(reply.status, 500);
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 0);
    assert_eq!(
        api.db.count("SELECT count(*) FROM idempotency_keys").await,
        0
    );
    assert_eq!(api.db.count("SELECT count(*) FROM error_patterns").await, 1);
    let after: Vec<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, cause FROM error_instances ORDER BY id")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn f09_r01_user_a_cannot_touch_user_b_rows_in_the_diagnosis_calls() {
    let api = Api::new().await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let detail = attempt_detail(a, Uuid::now_v7(), 1, &[], questions(3, 2), api.now());
    graded(&api, a, &detail).await;
    let prompt = api.get_as(b, &url(&detail, 0)).await;
    let queue = api
        .get_as(
            b,
            &format!("/api/v1/attempts/{}/diagnoses", detail.attempt_id),
        )
        .await;
    let suggestion = api
        .post_as(
            b,
            &format!("{}/suggestion", url(&detail, 0)),
            &facts(0, &json!([]), Value::Null),
            Some(&key()),
        )
        .await;
    let save = api
        .post_as(b, &url(&detail, 0), &base_body("TRAP"), Some(&key()))
        .await;
    for reply in [&prompt, &queue, &suggestion, &save] {
        assert_eq!(reply.status, 404);
        assert_eq!(reply.code(), "NOT_FOUND");
    }
    assert_eq!(api.db.count("SELECT count(*) FROM diagnoses").await, 0);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM error_instances WHERE cause_by = 'user'")
            .await,
        0
    );
}
