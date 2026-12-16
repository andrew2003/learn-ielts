//! A whole-exam file (F01-R04, F01-R22): Listening is read in full, the pages of Reading, Writing
//! and Speaking are recognised and kept as originals with the completed test.
#![cfg(test)]

use crate::support;

use serde_json::{Value, json};
use support::Caller;
use support::flow::{Flow, Rules, Spec, whole_exam_role};
use support::get;
use uuid::Uuid;

async fn whole_exam(rules: Rules) -> Flow {
    let flow = Flow::start(Spec {
        rules: Rules {
            roles: Some(whole_exam_role),
            pages: Some(20),
            ..rules
        },
        ..Spec::default()
    })
    .await;
    flow.confirm_audio().await;
    flow.pump().await;
    flow
}

async fn in_use(flow: &Flow, file: Uuid) -> bool {
    let mut tx = flow.api.db.pool.begin().await.unwrap();
    let used = content::store::files::is_in_use(&mut tx, file)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    used
}

fn pages_of(input: &Value, key: &str) -> Vec<i64> {
    input[key]
        .as_array()
        .map(|list| list.iter().filter_map(|p| p["pdf_page"].as_i64()).collect())
        .unwrap_or_default()
}

async fn originals(flow: &Flow) -> Vec<(String, i64, i64)> {
    sqlx::query_as(
        "SELECT skill, count(*), min(pdf_page)::bigint FROM test_originals GROUP BY skill ORDER BY skill",
    )
    .fetch_all(&flow.api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f01_r04_whole_exam_keeps_reading_writing_speaking_pages() {
    let flow = whole_exam(Rules::default()).await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert_eq!(
        state["sections"],
        json!({
            "listening": {"questions": 40, "needs_check": 2},
            "reading": {"state": "stored_original", "pages": 5},
            "writing": {"state": "stored_original", "pages": 2},
            "speaking": {"state": "stored_original", "pages": 2},
        })
    );
    let result: Value = sqlx::query_scalar(
        "SELECT result FROM import_steps WHERE import_id = $1 AND name = 'recognized'",
    )
    .bind(Uuid::parse_str(&flow.import).unwrap())
    .fetch_one(&flow.api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        result["originals"],
        json!({"reading": 5, "writing": 2, "speaking": 2})
    );
    let ocr = flow.jobs_of("import.ocr");
    assert_eq!(ocr.len(), 1);
    assert_eq!(pages_of(&ocr[0].input, "question_pages"), [3, 4, 5, 6]);
    assert_eq!(pages_of(&ocr[0].input, "answer_pages"), [7]);
    let every_page: Vec<i64> = flow
        .ai
        .created()
        .into_iter()
        .filter(|(_, job)| job.kind == "import.ocr" || job.kind == "import.transcript")
        .flat_map(|(_, job)| {
            ["question_pages", "answer_pages", "pages"]
                .iter()
                .flat_map(|key| pages_of(&job.input, key))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        every_page.iter().all(|page| *page <= 9),
        "a Reading, Writing or Speaking page never reaches the readers: {every_page:?}"
    );
}

#[tokio::test]
async fn f01_r22_a_wrong_page_can_be_moved_back() {
    let flow = whole_exam(Rules::default()).await;
    let jobs_before = flow.ai.created().len();
    let reply = flow
        .move_pages(
            flow.owner,
            &json!([{"page": 12, "skill": "writing"}, {"page": 13, "skill": "none"}]),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let sections = reply.json()["sections"].clone();
    assert_eq!(sections["reading"]["pages"], 3);
    assert_eq!(sections["writing"]["pages"], 3);
    assert_eq!(sections["speaking"]["pages"], 2);
    flow.pump().await;
    assert_eq!(flow.ai.created().len(), jobs_before, "no step runs again");

    let listening = flow
        .move_pages(flow.owner, &json!([{"page": 4, "skill": "reading"}]))
        .await;
    assert_eq!(listening.status, 422, "{}", listening.text());
    assert_eq!(listening.json()["errors"][0]["field"], "moves[0].page");
    assert_eq!(listening.json()["errors"][0]["code"], "PAGE_IS_LISTENING");
    let too_far = flow
        .move_pages(flow.owner, &json!([{"page": 99, "skill": "reading"}]))
        .await;
    assert_eq!(too_far.json()["errors"][0]["code"], "OUT_OF_RANGE");
    let bad_skill = flow
        .move_pages(flow.owner, &json!([{"page": 12, "skill": "listening"}]))
        .await;
    assert_eq!(bad_skill.status, 422, "{}", bad_skill.text());
    let stranger = flow
        .move_pages(Caller::new(), &json!([{"page": 12, "skill": "reading"}]))
        .await;
    assert_eq!(stranger.status, 404, "{}", stranger.text());
    let after = flow.state().await["sections"].clone();
    assert_eq!(
        after["writing"]["pages"], 3,
        "the refused moves changed nothing"
    );

    assert_eq!(flow.complete(true).await.status, 200);
    let late = flow
        .move_pages(flow.owner, &json!([{"page": 12, "skill": "reading"}]))
        .await;
    assert_eq!(late.status, 409, "{}", late.text());
    assert_eq!(late.code(), "NOT_A_DRAFT");
}

#[tokio::test]
async fn f01_r04_originals_are_kept_with_the_test() {
    let flow = whole_exam(Rules::default()).await;
    let done = flow.complete(true).await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(
        originals(&flow).await,
        [
            ("reading".to_owned(), 5, 10),
            ("speaking".to_owned(), 2, 17),
            ("writing".to_owned(), 2, 15)
        ]
    );
    let file: Uuid = sqlx::query_scalar("SELECT DISTINCT file_id FROM test_originals")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(file, flow.pdfs[0]);
    let test_id: Uuid = sqlx::query_scalar("SELECT id FROM tests")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    let detail = flow
        .api
        .send(
            flow.api
                .as_user(get(&format!("/api/v1/tests/{test_id}")), flow.owner),
        )
        .await
        .json();
    assert_eq!(
        detail["stored_originals"],
        json!([
            {"skill": "reading", "pages": 5},
            {"skill": "writing", "pages": 2},
            {"skill": "speaking", "pages": 2},
        ])
    );
    assert!(
        !detail.to_string().contains(&file.to_string()),
        "no file id in the test"
    );
    assert_eq!(
        detail["sections"].as_array().unwrap().len(),
        1,
        "no section for those skills"
    );
    let stranger = flow
        .api
        .send(
            flow.api
                .as_user(get(&format!("/api/v1/tests/{test_id}")), Caller::new()),
        )
        .await;
    assert_eq!(stranger.status, 404);

    let trashed = flow
        .api
        .send(flow.api.as_user(
            support::delete(&format!("/api/v1/imports/{}", flow.import)).fresh_key(),
            flow.owner,
        ))
        .await;
    assert_eq!(trashed.status, 204);
    assert!(
        in_use(&flow, file).await,
        "the original pages keep the file"
    );
    let removed = flow
        .api
        .send(flow.api.as_user(
            support::delete(&format!("/api/v1/tests/{test_id}")).fresh_key(),
            flow.owner,
        ))
        .await;
    assert_eq!(removed.status, 204, "{}", removed.text());
    assert!(
        in_use(&flow, file).await,
        "a test in the trash still holds them"
    );
    let purged = content::store::trash::purge_trashed(
        &flow.api.db.pool,
        flow.api.now() + time::Duration::days(31),
    )
    .await
    .unwrap();
    assert_eq!(purged, 1);
    assert!(
        originals(&flow).await.is_empty(),
        "the rows go with the test"
    );
    assert!(!in_use(&flow, file).await, "then the file can go");
}

#[tokio::test]
async fn f01_r05_listening_under_forty_is_incomplete() {
    let flow = whole_exam(Rules {
        questions: Some(38),
        ..Rules::default()
    })
    .await;
    assert_eq!(flow.state().await["sections"]["listening"]["questions"], 38);
    assert_eq!(flow.complete(false).await.code(), "WARNINGS_NOT_CONFIRMED");
    assert_eq!(flow.complete(true).await.status, 200);
    let test_id: Uuid = sqlx::query_scalar("SELECT id FROM tests")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    let detail = flow
        .api
        .send(
            flow.api
                .as_user(get(&format!("/api/v1/tests/{test_id}")), flow.owner),
        )
        .await
        .json();
    assert!(
        detail["labels"]
            .as_array()
            .unwrap()
            .contains(&json!("incomplete")),
        "{detail}"
    );
    let section = &detail["sections"][0];
    assert_eq!(section["complete"], false);
    assert_eq!(section["exam_allowed"], false);
    assert!(
        section["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("MISSING_QUESTIONS"))
    );
    assert!(
        !detail.to_string().contains("band"),
        "no band anywhere: {detail}"
    );
}

#[tokio::test]
async fn f01_r04_an_old_import_without_those_roles_still_works() {
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview");
    assert_eq!(
        state["sections"],
        json!({"listening": {"questions": 40, "needs_check": 2}})
    );
    assert_eq!(flow.complete(true).await.status, 200);
    assert!(originals(&flow).await.is_empty());
}
