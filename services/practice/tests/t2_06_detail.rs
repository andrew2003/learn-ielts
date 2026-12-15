//! The internal detail of a graded attempt, for the error log of `learning`.

#![cfg(test)]

mod support;

use practice::store::grades::{self, NewGrade};
use serde_json::{Value, json};
use support::{Api, Caller, Reply, answers_body, get, op, post, snapshot_of};
use uuid::Uuid;

async fn detail(api: &Api, attempt_id: &str, user_id: Uuid, version: Option<i32>) -> Reply {
    let mut path = format!("/internal/v1/attempts/{attempt_id}/detail?user_id={user_id}");
    if let Some(version) = version {
        path.push_str(&format!("&grade_version={version}"));
    }
    api.send(api.as_service(get(&path))).await
}

/// Eight groups of five questions; group 2 is a form, group 8 (Q36 to Q40) a choose-two.
fn grouped(snapshot: &mut Value) {
    let groups: Vec<Value> = (1..=8u32)
        .map(|position| {
            let kind = match position {
                2 => "form_completion",
                8 => "multiple_choice_many",
                _ => "note_completion",
            };
            json!({
                "position": position,
                "part": position.div_ceil(2),
                "type": kind,
                "first_question": (position - 1) * 5 + 1,
                "last_question": position * 5,
                "instruction": format!("Group {position}"),
            })
        })
        .collect();
    snapshot["question_groups"] = json!(groups);
    for question in snapshot["questions"].as_array_mut().unwrap() {
        let number = question["number"].as_u64().unwrap();
        question["question_group"] = json!((number - 1) / 5 + 1);
    }
}

fn with_evidence(answers: &mut Value) {
    for item in answers["items"].as_array_mut().unwrap() {
        let number = item["number"].as_i64().unwrap();
        if number <= 10 {
            item["evidence"] = json!({
                "text": format!("Sentence {number}."),
                "start_ms": number * 1000,
                "end_ms": number * 1000 + 500,
            });
        } else if number == 11 {
            item["evidence"] = json!({"text": "Sentence 11."});
        }
    }
}

fn numbers(body: &Value) -> Vec<u64> {
    body["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|question| question["number"].as_u64().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r14_detail_gives_every_question_of_the_attempt() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.started_custom(caller, grouped, with_evidence).await;
    let mut ops: Vec<Value> = (1..=30).map(|n| api.right(&exam, n, 1)).collect();
    ops[4] = op(&exam.questions[4], 1, json!("zzz"), api.now());
    let submitted = api.submit(&exam, "user", &ops).await;
    assert_eq!(submitted.status, 200, "{}", submitted.text());

    let reply = detail(&api, &exam.id, caller.user_id, None).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    let body = reply.json();
    assert_eq!(body["attempt_id"], json!(exam.id));
    assert_eq!(body["user_id"], json!(caller.user_id));
    assert_eq!(body["skill"], "listening");
    assert_eq!(body["mode"], "exam");
    assert_eq!(body["state"], "graded");
    for name in ["section_id", "test_id", "version_id"] {
        assert_eq!(body[name], exam.snapshot[name], "{name}");
    }
    assert_eq!(body["grade_version"], 1);
    assert!(body["graded_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(body["flags"], json!([]));
    assert_eq!(numbers(&body), (1..=40).collect::<Vec<u64>>());
    let questions = body["questions"].as_array().unwrap();
    let wrong = questions.iter().filter(|q| q["correct"] == false).count();
    assert_eq!(wrong, 11);

    let first = &questions[0];
    assert_eq!(first["question_id"], json!(exam.questions[0]));
    assert_eq!(first["part"], 1);
    assert_eq!(first["type"], "note_completion");
    assert_eq!(first["correct"], true);
    assert_eq!(first["given"], "a1");
    assert_eq!(first["accepted"], json!(["a1"]));
    assert_eq!(
        first["evidence"],
        json!({"text": "Sentence 1.", "start_ms": 1000, "end_ms": 1500})
    );
    let fifth = &questions[4];
    assert_eq!(
        (&fifth["correct"], &fifth["given"], &fifth["accepted"]),
        (&json!(false), &json!("zzz"), &json!(["a5"]))
    );
    assert_eq!(questions[6]["type"], "form_completion");
    assert_eq!(questions[10]["evidence"], json!({"text": "Sentence 11."}));
    assert!(questions[11].get("evidence").is_none());
    assert!(questions[11].get("group").is_none());
    let blank = &questions[38];
    assert_eq!(blank["type"], "multiple_choice_many");
    assert_eq!(blank["correct"], false);
    assert_eq!(blank["given"], Value::Null);
    assert_eq!(blank["accepted"], json!(["north"]));
    assert_eq!(
        blank["group"],
        json!({"id": Uuid::from_u128(0x39), "questions": [39, 40], "order": "any"})
    );
    for question in questions {
        let keys: Vec<&str> = question
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for key in &keys {
            assert!(
                [
                    "question_id",
                    "number",
                    "part",
                    "type",
                    "correct",
                    "given",
                    "accepted",
                    "evidence",
                    "group"
                ]
                .contains(key),
                "{key}"
            );
        }
    }

    let unknown = detail(&api, &exam.id, caller.user_id, Some(2)).await;
    assert_eq!(unknown.status, 409, "{}", unknown.text());
    assert_eq!(unknown.code(), "NOT_GRADED");
    let named = detail(&api, &exam.id, caller.user_id, Some(1)).await;
    assert_eq!(named.status, 200);
    assert_eq!(named.json()["questions"], body["questions"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r14_detail_picks_the_grade_version() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.started_exam(caller).await;
    let ops: Vec<Value> = (1..=38).map(|n| api.right(&exam, n, 1)).collect();
    assert_eq!(api.submit(&exam, "user", &ops).await.status, 200);
    let first = detail(&api, &exam.id, caller.user_id, None).await.json();
    assert_eq!(first["questions"][0]["correct"], true);
    assert!(
        first["questions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|question| question.get("type").is_none()),
        "no groups in the snapshot, so no type"
    );

    let mut items = first["questions"].clone();
    items[0]["correct"] = json!(false);
    let flags = vec!["INTERRUPTED".to_owned()];
    let mut conn = api.db.pool.acquire().await.unwrap();
    let written = grades::insert(
        &mut conn,
        &NewGrade {
            id: Uuid::now_v7(),
            attempt_id: exam.uuid(),
            grade_version: 2,
            raw: 37,
            max: 40,
            band: None,
            band_table_version: None,
            band_note: None,
            flags: &flags,
            items: &items,
            event_id: Uuid::now_v7(),
            correction_id: None,
            now: api.now(),
        },
    )
    .await
    .unwrap();
    assert!(written);
    drop(conn);

    let newest = detail(&api, &exam.id, caller.user_id, None).await.json();
    assert_eq!(newest["grade_version"], 2);
    assert_eq!(newest["flags"], json!(["INTERRUPTED"]));
    assert_eq!(newest["questions"][0]["correct"], false);
    let older = detail(&api, &exam.id, caller.user_id, Some(1)).await.json();
    assert_eq!(older["grade_version"], 1);
    assert_eq!(older["questions"][0]["correct"], true);
    assert_eq!(
        detail(&api, &exam.id, caller.user_id, Some(3)).await.code(),
        "NOT_GRADED"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r14_detail_of_an_attempt_not_graded_is_409() {
    let api = Api::new().await;
    let caller = Caller::new();
    let exam = api.started_exam(caller).await;
    let reply = detail(&api, &exam.id, caller.user_id, None).await;
    assert_eq!(reply.status, 409, "{}", reply.text());
    assert_eq!(reply.code(), "NOT_GRADED");
    assert!(!reply.text().contains("questions"));
}

#[tokio::test(flavor = "multi_thread")]
async fn f09_r14_detail_of_a_group_selection_has_only_the_chosen_groups() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    let mut snapshot = snapshot_of(section, &[1, 2, 3, 4]);
    grouped(&mut snapshot);
    api.content.answer(Ok(snapshot.clone()));
    api.content.answer_answers(Ok(answers_body(&snapshot)));
    let created = api
        .call(
            caller,
            post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": "practice",
                "target": {"type": "question_groups", "id": section, "positions": [2, 8]},
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let created = created.json();
    let id = created["id"].as_str().unwrap();
    let question_id = snapshot["questions"][5]["id"].as_str().unwrap();
    let submitted = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{id}/submit")).json(&json!({
                "lease_token": created["lease_token"],
                "reason": "user",
                "final_ops": [op(question_id, 1, json!("a6"), api.now())],
            })),
        )
        .await;
    assert_eq!(submitted.status, 200, "{}", submitted.text());

    let reply = detail(&api, id, caller.user_id, None).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["mode"], "practice");
    assert_eq!(body["flags"], json!(["GROUP_SELECTION"]));
    assert_eq!(numbers(&body), [6, 7, 8, 9, 10, 36, 37, 38, 39, 40]);
    assert_eq!(body["questions"][0]["correct"], true);
    assert_eq!(body["questions"][0]["type"], "form_completion");
    assert_eq!(body["questions"][9]["type"], "multiple_choice_many");
}
