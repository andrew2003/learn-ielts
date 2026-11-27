#![cfg(test)]

mod support;

use practice::domain::snapshot::Snapshot;
use serde_json::{Value, json};
use support::{Api, Caller, snapshot_of};
use uuid::Uuid;

fn with_layout(section: Uuid) -> Value {
    let mut value = snapshot_of(section, &[1, 2, 3, 4]);
    value["question_groups"] = json!([
        {"position": 1, "part": 4, "type": "multiple_choice_many", "first_question": 39,
         "last_question": 40, "instruction": "Choose TWO letters", "shared_text": "Text",
         "options": [{"letter": "A", "text": "one", "key": "SECRETVALUE-key"}],
         "answer": "SECRETVALUE-answer"}
    ]);
    value["questions"][38]["question_group"] = json!(1);
    value["questions"][38]["options"] =
        json!([{"letter": "A", "text": "one", "answer": "SECRETVALUE-a"}]);
    value["questions"][38]["body"] = json!({"options": ["SECRETVALUE-body"]});
    value
}

#[test]
fn f02_r12_old_snapshot_still_loads() {
    let old = snapshot_of(Uuid::now_v7(), &[1, 2, 3, 4]);
    let snapshot = Snapshot::from_value(old).unwrap();
    assert!(snapshot.question_groups.is_none());
    assert!(snapshot.questions[0].options.is_none());
    assert!(snapshot.questions[0].question_group.is_none());
    let text = serde_json::to_string(&snapshot).unwrap();
    assert!(!text.contains("question_groups"));
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r12_content_serves_layout_fields() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.content.answer(Ok(with_layout(section)));
    let created = api.create_exam(caller, section, "Chrome").await;
    assert_eq!(created.status, 201, "{}", created.text());
    let id = created.json()["id"].as_str().unwrap().to_owned();
    let reply = api.content_of(caller, &id).await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(
        body["question_groups"],
        json!([
            {"position": 1, "part": 4, "type": "multiple_choice_many", "first_question": 39,
             "last_question": 40, "instruction": "Choose TWO letters", "shared_text": "Text",
             "options": [{"letter": "A", "text": "one"}]}
        ])
    );
    assert_eq!(body["questions"][38]["question_group"], 1);
    assert_eq!(
        body["questions"][38]["options"],
        json!([{"letter": "A", "text": "one"}])
    );
    assert!(body["questions"][0].get("options").is_none());
    assert!(!reply.text().contains("SECRETVALUE"));
    assert!(body["questions"][38].get("body").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r12_an_attempt_without_layout_has_no_question_groups_field() {
    let api = Api::new().await;
    let caller = Caller::new();
    let created = api.open_exam(caller).await;
    let id = created["id"].as_str().unwrap().to_owned();
    let content = api.content_of(caller, &id).await.json();
    assert!(content.get("question_groups").is_none());
}
