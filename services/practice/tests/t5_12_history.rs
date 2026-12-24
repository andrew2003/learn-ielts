//! The attempt history of a learner and the facts `learning` builds its progress from.

#![cfg(test)]

mod support;

use practice::content::ContentError;
use serde_json::{Value, json};
use support::{Api, Caller, Reply, answers_body, get, op, post, question_ids, snapshot_of};
use uuid::Uuid;

/// A submitted attempt and what it was made of.
struct Done {
    id: String,
    test_id: Uuid,
}

/// Creates an attempt of `mode` on a new section and submits it with the first `right` answers
/// correct. `edit` changes the snapshot content sends.
async fn submitted(
    api: &Api,
    caller: Caller,
    mode: &str,
    right: usize,
    edit: impl FnOnce(&mut Value),
) -> Done {
    let section = Uuid::now_v7();
    let mut snapshot = snapshot_of(section, &[1, 2, 3, 4]);
    edit(&mut snapshot);
    api.content.answer(Ok(snapshot.clone()));
    api.content.answer_answers(Ok(answers_body(&snapshot)));
    let created = api
        .call(
            caller,
            post("/api/v1/attempts").fresh_key().json(&json!({
                "mode": mode,
                "target": {"type": "section", "id": section},
                "options": {"device_name": "Chrome"},
            })),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let body = created.json();
    let id = body["id"].as_str().unwrap().to_owned();
    let token = body["lease_token"].as_str().unwrap().to_owned();
    if mode == "exam" {
        for (seq, kind) in [
            (1, "sound_check_passed"),
            (2, "audio_ready"),
            (3, "exam_started"),
        ] {
            let reply = api
                .call(
                    caller,
                    post(&format!("/api/v1/attempts/{id}/events")).json(&json!({
                        "lease_token": token,
                        "type": kind,
                        "client_ts": api.now().format(&time::format_description::well_known::Rfc3339).unwrap(),
                        "seq": seq,
                    })),
                )
                .await;
            assert_eq!(reply.status, 200, "{kind}: {}", reply.text());
        }
    }
    let questions = question_ids(api, caller, &id).await;
    let ops: Vec<Value> = (1..=right)
        .map(|number| {
            op(
                &questions[number - 1],
                1,
                json!(format!("a{number}")),
                api.now(),
            )
        })
        .collect();
    let mut submit = json!({"lease_token": token, "reason": "user"});
    if !ops.is_empty() {
        submit["final_ops"] = json!(ops);
    }
    let reply = api
        .call(
            caller,
            post(&format!("/api/v1/attempts/{id}/submit"))
                .fresh_key()
                .json(&submit),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    Done {
        id,
        test_id: serde_json::from_value(snapshot["test_id"].clone()).unwrap(),
    }
}

async fn history(api: &Api, caller: Caller, query: &str) -> Reply {
    api.call(caller, get(&format!("/api/v1/history{query}")))
        .await
}

async fn ids(api: &Api, caller: Caller, query: &str) -> Vec<String> {
    let reply = history(api, caller, query).await;
    assert_eq!(reply.status, 200, "{query}: {}", reply.text());
    reply.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["attempt_id"].as_str().unwrap().to_owned())
        .collect()
}

fn rfc3339(api: &Api) -> String {
    api.now()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r08_history_filters_and_paging() {
    let api = Api::new().await;
    let caller = Caller::new();
    let before = rfc3339(&api);
    api.clock.advance(1);
    // Two attempts submitted at the same instant, then a practice one a minute later.
    let first = submitted(&api, caller, "exam", 30, |snapshot| {
        snapshot["source_kind"] = json!("official");
    })
    .await;
    let second = submitted(&api, caller, "exam", 0, |_| {}).await;
    api.clock.advance(60);
    let middle = rfc3339(&api);
    let third = submitted(&api, caller, "practice", 5, |_| {}).await;
    // Still open: never in the history.
    api.open_exam(caller).await;

    let mut same_time = [first.id.clone(), second.id.clone()];
    same_time.sort();
    same_time.reverse();
    let all = vec![third.id.clone(), same_time[0].clone(), same_time[1].clone()];
    assert_eq!(ids(&api, caller, "").await, all);
    assert_eq!(
        history(&api, caller, "").await.json()["next_cursor"],
        Value::Null
    );

    let mut walked = Vec::new();
    let mut query = "?limit=1".to_owned();
    loop {
        let page = history(&api, caller, &query).await.json();
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        walked.push(items[0]["attempt_id"].as_str().unwrap().to_owned());
        match page["next_cursor"].as_str() {
            Some(cursor) => query = format!("?limit=1&cursor={cursor}"),
            None => break,
        }
    }
    assert_eq!(walked, all);

    assert_eq!(ids(&api, caller, "?skill=listening").await, all);
    assert!(ids(&api, caller, "?skill=reading").await.is_empty());
    assert_eq!(
        ids(&api, caller, "?mode=practice").await,
        vec![third.id.clone()]
    );
    assert_eq!(ids(&api, caller, "?mode=exam").await, all[1..]);
    assert_eq!(
        ids(&api, caller, &format!("?from={middle}")).await,
        vec![third.id.clone()]
    );
    assert_eq!(ids(&api, caller, &format!("?to={middle}")).await, all[1..]);
    assert_eq!(
        ids(
            &api,
            caller,
            &format!("?from={before}&to={middle}&mode=exam")
        )
        .await,
        all[1..]
    );
    assert_eq!(
        ids(&api, caller, &format!("?test_id={}", first.test_id)).await,
        vec![first.id.clone()]
    );
    assert_eq!(
        ids(
            &api,
            caller,
            &format!("?test_id={}&test_id={}", first.test_id, third.test_id)
        )
        .await,
        vec![third.id.clone(), first.id.clone()]
    );

    let reply = history(&api, caller, &format!("?test_id={}", first.test_id)).await;
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    let item = reply.json()["items"][0].clone();
    let keys: Vec<&str> = item
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "attempt_id",
            "band",
            "flags",
            "max",
            "mode",
            "raw",
            "section_id",
            "skill",
            "source_kind",
            "state",
            "submitted_at",
            "test_id",
            "version_id"
        ]
    );
    assert_eq!(
        (&item["raw"], &item["max"], &item["band"]),
        (&json!(30), &json!(40), &json!(7.0))
    );
    assert_eq!(item["state"], "graded");
    assert_eq!(item["source_kind"], "official");
    let text = history(&api, caller, "").await.text();
    // A whole JSON string: an id may well end in the same two letters as an answer.
    for secret in ["\"a1\"", "accepted", "given", "lease", "ls_"] {
        assert!(!text.contains(secret), "{secret}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r08_an_ungraded_attempt_is_listed_without_a_score() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    api.content.answer_answers(Err(ContentError::Unavailable));
    let exam = api.create_exam(caller, section, "Chrome").await.json();
    let id = exam["id"].as_str().unwrap();
    support::submit_by_store(&api, id).await;

    let item = history(&api, caller, "").await.json()["items"][0].clone();
    assert_eq!(item["attempt_id"], json!(id));
    assert_eq!(item["state"], "submitted");
    for name in ["raw", "max", "band", "source_kind"] {
        assert_eq!(item[name], Value::Null, "{name}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r08_a_bad_filter_cursor_or_range_is_refused() {
    let api = Api::new().await;
    let caller = Caller::new();
    let many: Vec<String> = (0..101)
        .map(|_| format!("test_id={}", Uuid::now_v7()))
        .collect();
    let cases = [
        ("cursor=nonsense".to_owned(), "cursor"),
        ("limit=0".to_owned(), "limit"),
        ("limit=51".to_owned(), "limit"),
        ("limit=x".to_owned(), "limit"),
        ("skill=maths".to_owned(), "skill"),
        ("mode=test".to_owned(), "mode"),
        ("from=yesterday".to_owned(), "from"),
        ("to=2026-01-01".to_owned(), "to"),
        (
            "from=2026-02-01T00:00:00Z&to=2026-01-01T00:00:00Z".to_owned(),
            "to",
        ),
        ("test_id=1".to_owned(), "test_id"),
        (many.join("&"), "test_id"),
    ];
    for (query, field) in cases {
        let reply = history(&api, caller, &format!("?{query}")).await;
        assert_eq!(reply.status, 422, "{field}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field, "{query}");
    }
    let hundred = many[..100].join("&");
    assert_eq!(
        history(&api, caller, &format!("?{hundred}")).await.status,
        200
    );
    // A percent-encoded instant is read like a plain one.
    let encoded = "?from=2026-01-01T00%3A00%3A00%2B07%3A00";
    assert_eq!(history(&api, caller, encoded).await.status, 200);
    assert_eq!(api.send(get("/api/v1/history")).await.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r01_user_a_never_sees_b() {
    let api = Api::new().await;
    let owner = Caller::new();
    let other = Caller::new();
    let done = submitted(&api, owner, "exam", 30, |_| {}).await;
    assert!(ids(&api, other, "").await.is_empty());
    let by_test = format!("?test_id={}", done.test_id);
    assert!(ids(&api, other, &by_test).await.is_empty());
    let first = history(&api, owner, "?limit=1").await.json();
    assert_eq!(first["items"][0]["attempt_id"], json!(done.id));
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r01_the_detail_carries_what_progress_is_made_of() {
    let api = Api::new().await;
    let caller = Caller::new();
    let done = submitted(&api, caller, "exam", 30, |snapshot| {
        snapshot["source_kind"] = json!("practice");
        snapshot["trust"] = json!("recalled");
        snapshot["parts"][0]["topic"] = json!("travel");
        snapshot["parts"][2]["topic"] = json!("health");
    })
    .await;
    let detail = |id: String| {
        let path = format!(
            "/internal/v1/attempts/{id}/detail?user_id={}",
            caller.user_id
        );
        let api = &api;
        async move { api.send(api.as_service(get(&path))).await.json() }
    };
    let body = detail(done.id.clone()).await;
    assert!(body["submitted_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(body["max"], 40);
    assert_eq!(body["band"], 7.0);
    assert_eq!(body["band_table_version"], 1);
    assert!(body.get("band_note").is_none());
    assert_eq!(body["source_kind"], "practice");
    assert_eq!(body["trust"], "recalled");
    let questions = body["questions"].as_array().unwrap();
    assert_eq!(questions[0]["topic"], "travel");
    assert_eq!(questions[20]["topic"], "health");
    assert!(questions[10].get("topic").is_none());

    // What the exam client gets holds none of it.
    let content = api.content_of(caller, &done.id).await.json();
    for name in ["source_kind", "trust"] {
        assert!(content.get(name).is_none(), "{name}");
    }
    for part in content["parts"].as_array().unwrap() {
        assert!(part.get("topic").is_none(), "{part}");
    }

    // A score under the table, on a section with no label or source.
    let low = submitted(&api, caller, "exam", 2, |_| {}).await;
    let body = detail(low.id).await;
    assert_eq!(body["band_note"], "BELOW_4");
    for name in ["band", "band_table_version", "source_kind", "trust"] {
        assert!(body.get(name).is_none(), "{name}");
    }
    assert!(body["questions"][0].get("topic").is_none());
}
