//! Labels of a test, and the filters of the library that read them (F01-R10, F01-R20, F01-R23,
//! F02-R02).
#![cfg(test)]

mod support;

use std::collections::BTreeSet;

use serde_json::json;
use support::{Api, Caller, SeedTest, TreeSpec, count_statements, patch};
use uuid::Uuid;

async fn test_with(api: &Api, owner: Caller, title: &str) -> Uuid {
    api.finished_test(owner, title, &TreeSpec::default())
        .await
        .test_id
}

#[tokio::test]
async fn f01_r10_topic_filter_uses_the_effective_label() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let ai_only = test_with(&api, owner, "AI topic").await;
    let overridden = test_with(&api, owner, "User topic").await;
    let plain = test_with(&api, owner, "No topic").await;
    api.put_label(ai_only, "topic", 0, 0, "ai", "education")
        .await;
    api.put_label(overridden, "topic", 0, 0, "ai", "education")
        .await;
    api.put_label(overridden, "topic", 0, 0, "user", "travel_tourism")
        .await;

    let education = api.list_tests(owner, "topic=education").await;
    assert_eq!(education.status, 200, "{}", education.text());
    assert_eq!(Api::ids_of(&education), [ai_only]);
    let travel = api.list_tests(owner, "topic=travel_tourism").await;
    assert_eq!(Api::ids_of(&travel), [overridden]);
    let item = &travel.json()["items"][0];
    assert_eq!(
        item["topic"],
        json!({"value": "travel_tourism", "source": "user"})
    );
    let first = &education.json()["items"][0];
    assert_eq!(
        first["topic"],
        json!({"value": "education", "source": "ai"})
    );

    let all = api.list_tests(owner, "").await;
    let topics: Vec<(Uuid, serde_json::Value)> = all.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                Uuid::parse_str(i["id"].as_str().unwrap()).unwrap(),
                i["topic"].clone(),
            )
        })
        .collect();
    assert!(topics.contains(&(plain, serde_json::Value::Null)));

    let unknown = api.list_tests(owner, "topic=sports").await;
    assert_eq!(unknown.status, 422);
    assert_eq!(unknown.json()["errors"][0]["field"], "topic");
    assert_eq!(unknown.json()["errors"][0]["code"], "INVALID");
    let bad_type = api.list_tests(owner, "question_type=nonsense").await;
    assert_eq!(bad_type.status, 422);
    assert_eq!(bad_type.json()["errors"][0]["field"], "question_type");
}

#[tokio::test]
async fn f01_r10_question_type_filter_uses_the_label_before_the_recognised_type() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let recognised = test_with(&api, owner, "Recognised").await;
    let relabelled = test_with(&api, owner, "Relabelled").await;
    api.put_label(relabelled, "question_type", 0, 1, "ai", "matching")
        .await;
    api.put_label(relabelled, "question_type", 0, 11, "ai", "table_completion")
        .await;
    api.put_label(relabelled, "question_type", 0, 11, "user", "map_labelling")
        .await;

    let form = api.list_tests(owner, "question_type=form_completion").await;
    let form_ids: BTreeSet<Uuid> = Api::ids_of(&form).into_iter().collect();
    assert!(
        form_ids.contains(&recognised),
        "an unlabelled group keeps the recognised type"
    );
    assert!(
        form_ids.contains(&relabelled),
        "groups 3 and 4 are still recognised"
    );
    let matching = api
        .list_tests(owner, "question_type=matching&skill=listening")
        .await;
    assert_eq!(Api::ids_of(&matching), [relabelled]);
    let table = api
        .list_tests(owner, "question_type=table_completion")
        .await;
    assert!(
        Api::ids_of(&table).is_empty(),
        "the user label hides the AI label"
    );
    let map = api.list_tests(owner, "question_type=map_labelling").await;
    assert_eq!(Api::ids_of(&map), [relabelled]);
}

#[tokio::test]
async fn f02_r02_done_filter_uses_the_copy_of_practice() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let other = Caller::new();
    let finished = test_with(&api, owner, "Finished").await;
    let fresh = test_with(&api, owner, "Fresh").await;
    let others = test_with(&api, other, "Other person").await;
    let section = api.section_of(finished).await;
    api.mark_done(owner.user_id, section, "listening").await;

    let done = api.list_tests(owner, "done=true").await;
    assert_eq!(Api::ids_of(&done), [finished]);
    let not_done = api.list_tests(owner, "done=false").await;
    assert_eq!(Api::ids_of(&not_done), [fresh]);
    let reading = api.list_tests(owner, "done=true&skill=reading").await;
    assert_eq!(reading.status, 200);
    assert!(Api::ids_of(&reading).is_empty());
    let listening = api.list_tests(owner, "done=true&skill=listening").await;
    assert_eq!(Api::ids_of(&listening), [finished]);
    let maybe = api.list_tests(owner, "done=maybe").await;
    assert_eq!(maybe.status, 422);
    assert_eq!(maybe.json()["errors"][0]["field"], "done");

    let theirs = api.list_tests(other, "done=true").await;
    assert!(Api::ids_of(&theirs).is_empty());
    let theirs = api.list_tests(other, "done=false").await;
    assert_eq!(Api::ids_of(&theirs), [others]);
}

#[tokio::test]
async fn f02_r02_filters_combine_and_page() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    struct Made {
        id: Uuid,
        official: bool,
        form: bool,
        alpha: bool,
        education: bool,
        done: bool,
    }
    let mut made = Vec::new();
    for i in 0..25 {
        let spec = TreeSpec {
            question_type: if i % 3 == 0 {
                "note_completion"
            } else {
                "form_completion"
            },
            ..TreeSpec::default()
        };
        let title = format!("{} {i}", if i % 5 == 0 { "Alpha" } else { "Beta" });
        let mut seed = SeedTest::new(&title, &spec);
        seed.source_kind = if i % 2 == 0 {
            "official"
        } else {
            "user_upload"
        };
        let seeded = api.seed_complete(owner.user_id, &seed).await;
        if i % 4 == 0 {
            api.put_label(seeded.test_id, "topic", 0, 0, "ai", "education")
                .await;
        }
        if i % 7 == 0 {
            let section = api.section_of(seeded.test_id).await;
            api.mark_done(owner.user_id, section, "listening").await;
        }
        made.push(Made {
            id: seeded.test_id,
            official: i % 2 == 0,
            form: i % 3 != 0,
            alpha: i % 5 == 0,
            education: i % 4 == 0,
            done: i % 7 == 0,
        });
    }
    let newest_first: Vec<Uuid> = made.iter().rev().map(|m| m.id).collect();

    let everything = api
        .list_tests(
            owner,
            "skill=listening&source=official&topic=education&question_type=form_completion&q=Alpha&done=false",
        )
        .await;
    assert_eq!(everything.status, 200, "{}", everything.text());
    let expected: Vec<Uuid> = made
        .iter()
        .rev()
        .filter(|m| m.official && m.education && m.form && m.alpha && !m.done)
        .map(|m| m.id)
        .collect();
    assert_eq!(Api::ids_of(&everything), expected);
    assert!(!expected.is_empty(), "the combination must match something");

    let mut seen = Vec::new();
    let mut cursor = String::new();
    loop {
        let reply = api
            .list_tests(
                owner,
                &format!(
                    "source=official&question_type=form_completion&done=false&limit=3{cursor}"
                ),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        let body = reply.json();
        seen.extend(Api::ids_of(&reply));
        match body["next_cursor"].as_str() {
            Some(next) => cursor = format!("&cursor={next}"),
            None => break,
        }
    }
    let expected: Vec<Uuid> = made
        .iter()
        .rev()
        .filter(|m| m.official && m.form && !m.done)
        .map(|m| m.id)
        .collect();
    assert_eq!(seen, expected, "no repeat and no gap across pages");

    let all = api.list_tests(owner, "limit=100").await;
    assert_eq!(Api::ids_of(&all), newest_first);

    let (small, few) = count_statements(api.list_tests(owner, "limit=3")).await;
    let (large, many) = count_statements(api.list_tests(owner, "limit=25")).await;
    assert_eq!(small.json()["items"].as_array().unwrap().len(), 3);
    assert_eq!(large.json()["items"].as_array().unwrap().len(), 25);
    assert!(few > 0, "the counter must see the statements");
    assert_eq!(
        few, many,
        "the number of statements does not grow with the page"
    );
}

#[tokio::test]
async fn f01_r20_a_user_cannot_set_unknown_labels() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let stranger = Caller::new();
    let id = test_with(&api, owner, "Mine").await;
    let cases = [
        (
            json!({"labels": {"topic": "sports"}}),
            422,
            "labels.topic",
            "INVALID",
        ),
        (
            json!({"labels": {"groups": [{"first_question": 1, "question_type": "true_false_not_given"}]}}),
            422,
            "labels.groups[0].question_type",
            "INVALID",
        ),
        (
            json!({"labels": {"parts": [{"part": 9, "accent": "british"}]}}),
            422,
            "labels.parts[0].part",
            "INVALID",
        ),
        (
            json!({"labels": {"groups": [{"first_question": 5, "question_type": "form_completion"}]}}),
            422,
            "labels.groups[0].first_question",
            "UNKNOWN_TARGET",
        ),
        (json!({"colour": "red"}), 422, "colour", "UNKNOWN_FIELD"),
        (
            json!({"labels": {"topic": 5}}),
            422,
            "labels.topic",
            "INVALID",
        ),
        (
            json!({"visibility": "contribute"}),
            422,
            "visibility",
            "UNKNOWN_FIELD",
        ),
    ];
    for (body, status, field, code) in cases {
        let reply = api.patch_test(owner, id, &body).await;
        assert_eq!(reply.status, status, "{body}: {}", reply.text());
        let errors = reply.json()["errors"].clone();
        assert!(
            errors
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["field"] == field && e["code"] == code),
            "{body}: {errors}"
        );
    }
    let theirs = api
        .patch_test(stranger, id, &json!({"labels": {"topic": "education"}}))
        .await;
    assert_eq!(theirs.status, 404);
    let unknown = api
        .patch_test(
            owner,
            Uuid::now_v7(),
            &json!({"labels": {"topic": "education"}}),
        )
        .await;
    assert_eq!(
        theirs.without_trace()["code"],
        unknown.without_trace()["code"]
    );
    assert_eq!(api.db.count("SELECT count(*) FROM test_labels").await, 0);
    let title: String = sqlx::query_scalar("SELECT title FROM tests WHERE id = $1")
        .bind(id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(title, "Mine");
}

#[tokio::test]
async fn f01_r23_a_person_sets_and_clears_their_own_labels() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let id = test_with(&api, owner, "Mine").await;
    api.put_label(id, "topic", 0, 0, "ai", "education").await;
    api.put_label(id, "accent", 1, 0, "ai", "american").await;

    let set = api
        .patch_test(
            owner,
            id,
            &json!({
                "title": "Renamed",
                "labels": {
                    "topic": "travel_tourism",
                    "parts": [{"part": 1, "context": "academic_lecture", "accent": "british"}],
                    "groups": [{"first_question": 11, "question_type": "map_labelling"}]
                }
            }),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.text());
    let body = set.json();
    assert_eq!(body["title"], "Renamed");
    assert_eq!(
        body["topic"],
        json!({"value": "travel_tourism", "source": "user"})
    );
    let section = &body["sections"][0];
    let part1 = &section["parts"][0];
    assert_eq!(part1["part"], 1);
    assert_eq!(
        part1["context"],
        json!({"value": "academic_lecture", "source": "user"})
    );
    assert_eq!(
        part1["accent"],
        json!({"value": "british", "source": "user"})
    );
    assert_eq!(section["parts"][1]["context"], serde_json::Value::Null);
    let groups = section["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 4);
    assert_eq!(
        groups[0]["question_type"],
        json!({"value": "form_completion", "source": "import"})
    );
    assert_eq!(groups[1]["first_question"], 11);
    assert_eq!(
        groups[1]["question_type"],
        json!({"value": "map_labelling", "source": "user"})
    );

    let cleared = api
        .patch_test(
            owner,
            id,
            &json!({"labels": {"topic": null, "parts": [{"part": 1, "accent": null}]}}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.text());
    let body = cleared.json();
    assert_eq!(body["topic"], json!({"value": "education", "source": "ai"}));
    assert_eq!(
        body["sections"][0]["parts"][0]["accent"],
        json!({"value": "american", "source": "ai"})
    );
    assert_eq!(
        body["sections"][0]["parts"][0]["context"],
        json!({"value": "academic_lecture", "source": "user"}),
        "what was not named stays"
    );
    let ai_rows = api
        .db
        .count("SELECT count(*) FROM test_labels WHERE source = 'ai'")
        .await;
    assert_eq!(ai_rows, 2, "a person never touches an AI row");
}

#[tokio::test]
async fn f01_r20_patch_is_idempotent_and_owner_only() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let id = test_with(&api, owner, "Mine").await;
    let key = Uuid::now_v7();
    let path = format!("/api/v1/tests/{id}");
    let body = json!({"labels": {"topic": "education"}});
    let first = api
        .send(api.as_user(patch(&path).key(key).json(&body), owner))
        .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let second = api
        .patch_test(owner, id, &json!({"labels": {"topic": "travel_tourism"}}))
        .await;
    assert_eq!(second.status, 200);
    let replay = api
        .send(api.as_user(patch(&path).key(key).json(&body), owner))
        .await;
    assert_eq!(replay.status, 200);
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(
        replay.json()["topic"]["value"],
        "education",
        "the stored answer"
    );
    let topic: String =
        sqlx::query_scalar("SELECT value FROM test_labels WHERE test_id = $1 AND source = 'user'")
            .bind(id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(topic, "travel_tourism", "the repeat did not write again");
    let mismatch = api
        .send(
            api.as_user(
                patch(&path)
                    .key(key)
                    .json(&json!({"labels": {"topic": "transport"}})),
                owner,
            ),
        )
        .await;
    assert_eq!(mismatch.status, 409);
    assert_eq!(mismatch.code(), "IDEMPOTENCY_MISMATCH");

    for member in ["owner_id", "user_id"] {
        let reply = api
            .patch_test(owner, id, &json!({member: Uuid::now_v7().to_string()}))
            .await;
        assert_eq!(reply.status, 422, "{member}");
        assert_eq!(reply.json()["errors"][0]["code"], "UNKNOWN_FIELD");
    }
    let no_key = api.send(api.as_user(patch(&path).json(&body), owner)).await;
    assert_eq!(no_key.status, 400);
}

fn contract_paths() -> BTreeSet<String> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/api/openapi/content.yaml");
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
fn f01_r20_the_new_calls_are_served_and_in_the_contract_both_ways() {
    let contract = contract_paths();
    let served: BTreeSet<String> = content::api::route_paths()
        .into_iter()
        .map(str::to_owned)
        .collect();
    for path in [
        "/api/v1/trash/tests",
        "/api/v1/trash/tests/{test_id}/restore",
        "/internal/v1/versions/{version_id}/material",
        "/internal/v1/ai-sections",
        "/internal/v1/sections/candidates",
    ] {
        assert!(served.contains(path), "{path} is not served");
        assert!(contract.contains(path), "{path} is not in the contract");
    }
    for path in &served {
        assert!(path == "/ready" || contract.contains(path), "{path}");
    }
}
