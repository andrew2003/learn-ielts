#![cfg(test)]

use crate::support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use content::domain::answers::Source;
use content::domain::tree::{AnswerGroup, AnswerOrder};
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, answer, get, listening_content};
use uuid::Uuid;

struct Fixture {
    api: Api,
    owner: Caller,
    version_id: Uuid,
}

/// A finished test: question 1 has an original, an AI and a correction by the owner; question 2
/// an original and an AI answer; question 3 only an AI answer; question 4 none; questions 39 and
/// 40 are an "either order" group.
async fn fixture() -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec {
        both: vec![2],
        ai_only: vec![3],
        unanswered: vec![4],
        audio_parts: vec![],
        ..TreeSpec::default()
    };
    let mut tree = listening_content(&spec, &[]);
    for group in &mut tree.groups {
        for question in &mut group.questions {
            if question.number == 1 {
                question.answers = vec![
                    answer(Source::Original, &["book one"]),
                    answer(Source::Ai, &["ai one"]),
                    {
                        let mut mine = answer(Source::User, &["my one", "my other"]);
                        mine.created_by = Some(owner.user_id);
                        mine
                    },
                ];
            }
            if question.number == 5 {
                let mut other = answer(Source::User, &["somebody else's"]);
                other.created_by = Some(Uuid::now_v7());
                question.answers.push(other);
            }
            if question.number >= 39 {
                for given in &mut question.answers {
                    given.answer_group = Some(0);
                }
            }
        }
    }
    tree.answer_groups = vec![AnswerGroup {
        questions: vec![39, 40],
        accepted_set: vec!["north".to_owned(), "south".to_owned()],
        order: AnswerOrder::Any,
    }];
    let seed = SeedTest::new("Answers", &spec);
    let seeded = api.seed_content(owner.user_id, &seed, &tree, vec![]).await;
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
    Fixture {
        api,
        owner,
        version_id: seeded.version_id,
    }
}

async fn ask(fx: &Fixture, version: Uuid, user: Uuid) -> Reply {
    let path = format!("/internal/v1/versions/{version}/answers?user_id={user}");
    fx.api.send(fx.api.as_service(get(&path), "practice")).await
}

fn item(body: &Value, number: i64) -> Option<&Value> {
    body["items"]
        .as_array()?
        .iter()
        .find(|item| item["number"] == number)
}

#[tokio::test]
async fn f02_r06_answers_route_effective_answer() {
    let fx = fixture().await;
    let mine = ask(&fx, fx.version_id, fx.owner.user_id).await;
    assert_eq!(mine.status, 200, "{}", mine.text());
    let body = mine.json();
    assert_eq!(body["version_id"], json!(fx.version_id));
    // The owner's own correction wins over the book and the AI.
    assert_eq!(
        item(&body, 1).unwrap()["accepted"],
        json!(["my one", "my other"])
    );
    assert_eq!(item(&body, 1).unwrap()["source"], "user");
    assert_eq!(item(&body, 1).unwrap()["rule"], "exact_case_insensitive");
    // The original wins over the AI.
    assert_eq!(item(&body, 2).unwrap()["accepted"], json!(["a2"]));
    assert_eq!(item(&body, 2).unwrap()["source"], "original");
    // The AI answer only when there is nothing else.
    assert_eq!(item(&body, 3).unwrap()["accepted"], json!(["ai3"]));
    assert_eq!(item(&body, 3).unwrap()["source"], "ai");
    // A question with no answer is left out.
    assert!(item(&body, 4).is_none());
    assert_eq!(body["items"].as_array().unwrap().len(), 39);
    // Someone else's correction never counts for this user.
    assert_eq!(item(&body, 5).unwrap()["accepted"], json!(["a5"]));
    // Numbers come in order, and a group carries its set.
    let numbers: Vec<i64> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["number"].as_i64().unwrap())
        .collect();
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    assert_eq!(numbers, sorted);
    let grouped = item(&body, 39).unwrap();
    assert_eq!(grouped["group"]["questions"], json!([39, 40]));
    assert_eq!(grouped["group"]["accepted_set"], json!(["north", "south"]));
    assert_eq!(grouped["group"]["order"], "any");
    assert_eq!(
        grouped["group"]["id"],
        item(&body, 40).unwrap()["group"]["id"]
    );
    assert!(item(&body, 1).unwrap().get("group").is_none());
}

#[tokio::test]
async fn f02_r06_answers_route_access() {
    let fx = fixture().await;
    let stranger = Caller::new();
    let theirs = ask(&fx, fx.version_id, stranger.user_id).await;
    let nothing = ask(&fx, Uuid::now_v7(), fx.owner.user_id).await;
    assert_eq!(theirs.status, 404);
    assert_eq!(theirs.without_trace(), nothing.without_trace());
    assert!(!theirs.text().contains("accepted"));
    // No service token, or a user token: 401.
    let path = format!(
        "/internal/v1/versions/{}/answers?user_id={}",
        fx.version_id, fx.owner.user_id
    );
    let unsigned = fx.api.send(get(&path)).await;
    assert_eq!(unsigned.status, 401);
    let as_user = fx.api.send(fx.api.as_user(get(&path), fx.owner)).await;
    assert_eq!(as_user.status, 401);
    // The query must carry exactly one valid user id.
    for bad in ["", "?user_id=x", "?user_id=1&user_id=2"] {
        let url = format!("/internal/v1/versions/{}/answers{bad}", fx.version_id);
        let reply = fx.api.send(fx.api.as_service(get(&url), "practice")).await;
        assert_eq!(reply.status, 422, "{bad}: {}", reply.text());
    }
    let not_an_id = fx
        .api
        .send(fx.api.as_service(
            get("/internal/v1/versions/nope/answers?user_id=x"),
            "practice",
        ))
        .await;
    assert_eq!(not_an_id.status, 404);
}

#[tokio::test]
async fn f02_r06_answers_route_does_not_read_a_draft() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec {
        audio_parts: vec![],
        ..TreeSpec::default()
    };
    let tree = listening_content(&spec, &[]);
    let seeded = api
        .seed_content(owner.user_id, &SeedTest::new("Draft", &spec), &tree, vec![])
        .await;
    let path = format!(
        "/internal/v1/versions/{}/answers?user_id={}",
        seeded.version_id, owner.user_id
    );
    let reply = api.send(api.as_service(get(&path), "practice")).await;
    assert_eq!(reply.status, 404);
}

fn contract_paths() -> BTreeSet<String> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api/openapi/content.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let mut paths = BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        if line == "paths:" {
            inside = true;
        } else if inside && !line.starts_with(' ') && !line.is_empty() {
            break;
        } else if inside
            && let Some(path) = line.strip_prefix("  /")
            && let Some(path) = path.strip_suffix(':')
        {
            paths.insert(format!("/{path}"));
        }
    }
    paths
}

#[test]
fn f02_r06_answers_route_in_contract() {
    let contract = contract_paths();
    let served: BTreeSet<String> = content::api::route_paths()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert!(served.contains("/internal/v1/versions/{version_id}/answers"));
    for path in &served {
        assert!(path == "/ready" || contract.contains(path), "{path}");
    }
}
