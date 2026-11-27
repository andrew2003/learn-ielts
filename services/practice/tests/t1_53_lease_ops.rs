#![cfg(test)]

mod support;

use std::sync::Arc;

use serde_json::{Value, json};
use support::{Api, Caller, get, op, question_ids, submit_by_store};
use uuid::Uuid;

struct Room {
    api: Arc<Api>,
    caller: Caller,
    id: String,
    token: String,
    questions: Vec<String>,
}

async fn room() -> Room {
    let api = Arc::new(Api::new().await);
    let caller = Caller::new();
    let created = api.open_exam(caller).await;
    let id = created["id"].as_str().unwrap().to_owned();
    let questions = question_ids(&api, caller, &id).await;
    Room {
        api,
        caller,
        id,
        token: created["lease_token"].as_str().unwrap().to_owned(),
        questions,
    }
}

impl Room {
    fn op(&self, question: usize, seq: i64, value: Value) -> Value {
        op(&self.questions[question], seq, value, self.api.now())
    }

    async fn rows(&self, sql: &'static str) -> i64 {
        self.api.db.count(sql).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_same_op_three_times_is_stored_once() {
    let room = room().await;
    let first = room.op(0, 1, json!("library"));
    let id = first["op_id"].clone();
    let one = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            std::slice::from_ref(&first),
        )
        .await;
    assert_eq!(one.status, 200, "{}", one.text());
    assert_eq!(
        one.json(),
        json!({"applied": [id], "rejected": [], "version": 1})
    );
    let same = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            std::slice::from_ref(&first),
        )
        .await;
    assert_eq!(same.json(), one.json());
    // Three times in one request.
    let triple = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            &[first.clone(), first.clone(), first.clone()],
        )
        .await;
    assert_eq!(triple.status, 200);
    assert_eq!(triple.json()["applied"], json!([id, id, id]));
    assert_eq!(triple.json()["version"], 1);
    // Three at once.
    let handles: Vec<_> = (0..3)
        .map(|_| {
            let api = room.api.clone();
            let (caller, attempt, token, op) = (
                room.caller,
                room.id.clone(),
                room.token.clone(),
                first.clone(),
            );
            tokio::spawn(async move { api.save(caller, &attempt, &token, &[op]).await })
        })
        .collect();
    for handle in handles {
        let reply = handle.await.unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.json()["applied"], json!([id]));
        assert_eq!(reply.json()["version"], 1);
    }
    assert_eq!(room.rows("SELECT count(*) FROM attempt_ops").await, 1);
    assert_eq!(room.rows("SELECT count(*) FROM attempt_responses").await, 1);
    let status = room.api.status_of(room.caller, &room.id).await;
    assert_eq!(status.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_highest_seq_wins_whatever_the_arrival_order() {
    for order in [[5, 3], [3, 5]] {
        let room = room().await;
        let ops: Vec<Value> = order
            .iter()
            .map(|seq| room.op(0, *seq, json!(format!("v{seq}"))))
            .collect();
        let mut rejected = Vec::new();
        for op in &ops {
            let reply = room
                .api
                .save(room.caller, &room.id, &room.token, std::slice::from_ref(op))
                .await;
            assert_eq!(reply.status, 200);
            rejected.extend(reply.json()["rejected"].as_array().unwrap().clone());
        }
        let claimed = room.api.claim(room.caller, &room.id, "Same").await.json();
        assert_eq!(claimed["responses"].as_array().unwrap().len(), 1);
        assert_eq!(claimed["responses"][0]["value"], "v5");
        assert_eq!(claimed["responses"][0]["seq"], 5);
        assert_eq!(claimed["version"], 5);
        if order == [5, 3] {
            assert_eq!(rejected.len(), 1);
            assert_eq!(rejected[0]["reason"], "STALE");
            assert_eq!(rejected[0]["op_id"], ops[1]["op_id"]);
            assert_eq!(rejected[0]["current"]["seq"], 5);
            assert_eq!(rejected[0]["current"]["value"], "v5");
            // A resend of the rejected op says the same.
            let again = room
                .api
                .save(
                    room.caller,
                    &room.id,
                    claimed["lease_token"].as_str().unwrap(),
                    &[ops[1].clone()],
                )
                .await;
            assert_eq!(again.json()["rejected"][0]["reason"], "STALE");
            assert_eq!(again.json()["applied"], json!([]));
        } else {
            assert!(rejected.is_empty());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_same_seq_same_question_first_received_wins() {
    let room = room().await;
    let a = room.op(0, 7, json!("first"));
    let b = room.op(0, 7, json!("second"));
    let handles: Vec<_> = [a.clone(), b.clone()]
        .into_iter()
        .map(|op| {
            let api = room.api.clone();
            let (caller, attempt, token) = (room.caller, room.id.clone(), room.token.clone());
            tokio::spawn(async move { api.save(caller, &attempt, &token, &[op]).await })
        })
        .collect();
    let mut applied = 0;
    let mut conflicts = Vec::new();
    for handle in handles {
        let reply = handle.await.unwrap().json();
        applied += reply["applied"].as_array().unwrap().len();
        conflicts.extend(reply["rejected"].as_array().unwrap().clone());
    }
    assert_eq!(applied, 1);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["reason"], "SEQ_CONFLICT");
    assert_eq!(conflicts[0]["current"]["seq"], 7);
    let winner = conflicts[0]["current"]["value"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(winner == "first" || winner == "second");
    assert_ne!(
        conflicts[0]["op_id"],
        if winner == "first" {
            a["op_id"].clone()
        } else {
            b["op_id"].clone()
        }
    );
    // The same seq on two questions is no conflict.
    let c = room.op(1, 7, json!("x"));
    let d = room.op(2, 7, json!("y"));
    let both = room
        .api
        .save(room.caller, &room.id, &room.token, &[c, d])
        .await
        .json();
    assert_eq!(both["applied"].as_array().unwrap().len(), 2);
    assert_eq!(both["rejected"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_a_future_timestamp_is_rejected() {
    let room = room().await;
    let now = room.api.now();
    let far = op(
        &room.questions[0],
        1,
        json!("a"),
        now + time::Duration::minutes(10),
    );
    let near = op(
        &room.questions[1],
        2,
        json!("b"),
        now + time::Duration::minutes(1),
    );
    let past = op(
        &room.questions[2],
        3,
        json!("c"),
        now - time::Duration::hours(3),
    );
    let reply = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            &[far.clone(), near.clone(), past.clone()],
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["applied"], json!([near["op_id"], past["op_id"]]));
    assert_eq!(
        body["rejected"],
        json!([{"op_id": far["op_id"], "reason": "FUTURE_TIMESTAMP"}])
    );
    assert_eq!(body["version"], 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_bad_values_and_unknown_questions() {
    let room = room().await;
    let now = room.api.now();
    let long = "x".repeat(201);
    let eleven: Vec<String> = (0..11).map(|n| n.to_string()).collect();
    for (value, field) in [
        (json!(long), "ops[0].value"),
        (json!(eleven), "ops[0].value"),
        (json!({"a": 1}), "ops[0].value"),
        (json!(5), "ops[0].value"),
    ] {
        let reply = room
            .api
            .save(
                room.caller,
                &room.id,
                &room.token,
                &[op(&room.questions[0], 1, value, now)],
            )
            .await;
        assert_eq!(reply.status, 422, "{}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], field);
    }
    let foreign = op(&Uuid::now_v7().to_string(), 1, json!("a"), now);
    let wrong_shape = room.op(0, 2, json!(["A"]));
    let wrong_many = room.op(38, 3, json!("A"));
    let fine_many = room.op(38, 4, json!(["A", "C"]));
    let cleared = room.op(0, 5, Value::Null);
    let reply = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            &[
                foreign.clone(),
                wrong_shape.clone(),
                wrong_many.clone(),
                fine_many.clone(),
                cleared.clone(),
            ],
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(
        body["applied"],
        json!([fine_many["op_id"], cleared["op_id"]])
    );
    let reasons: Vec<(Value, Value)> = body["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["op_id"].clone(), r["reason"].clone()))
        .collect();
    assert_eq!(
        reasons,
        [
            (foreign["op_id"].clone(), json!("UNKNOWN_QUESTION")),
            (wrong_shape["op_id"].clone(), json!("INVALID_VALUE")),
            (wrong_many["op_id"].clone(), json!("INVALID_VALUE")),
        ]
    );
    let claimed = room.api.claim(room.caller, &room.id, "Chrome").await.json();
    let cleared_row = claimed["responses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["question_id"] == room.questions[0])
        .unwrap();
    assert_eq!(cleared_row["value"], Value::Null);
    // Body-level problems.
    let none = room.api.save(room.caller, &room.id, &room.token, &[]).await;
    assert_eq!(none.status, 422);
    let many: Vec<Value> = (0..101).map(|n| room.op(0, n + 10, json!("a"))).collect();
    let too_many = room
        .api
        .save(room.caller, &room.id, &room.token, &many)
        .await;
    assert_eq!(too_many.status, 422);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_after_submit_ops_are_kept_aside_and_not_graded() {
    let room = room().await;
    let before = room.op(0, 1, json!("kept"));
    room.api
        .save(room.caller, &room.id, &room.token, &[before])
        .await;
    submit_by_store(&room.api, &room.id).await;
    let late = room.op(0, 2, json!("late"));
    let saved = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            std::slice::from_ref(&late),
        )
        .await;
    assert_eq!(saved.status, 409);
    assert_eq!(saved.code(), "ALREADY_SUBMITTED");
    let item = json!({"attempt_id": room.id, "ops": [room.op(1, 3, json!("later"))]});
    let synced = room.api.sync(room.caller, &[item]).await;
    assert_eq!(synced.status, 200);
    assert_eq!(synced.json()["items"][0]["status"], "already_submitted");
    assert_eq!(
        room.rows("SELECT count(*) FROM attempt_ops WHERE outcome = 'aside'")
            .await,
        2
    );
    assert_eq!(room.rows("SELECT count(*) FROM attempt_responses").await, 1);
    let value: Value = sqlx::query_scalar("SELECT value FROM attempt_responses")
        .fetch_one(&room.api.db.pool)
        .await
        .unwrap();
    assert_eq!(value, json!("kept"));
    let claim = room.api.claim(room.caller, &room.id, "Chrome").await;
    assert_eq!(claim.status, 409);
    assert_eq!(claim.code(), "ALREADY_SUBMITTED");
    let put = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 0, &json!([]))
        .await;
    assert_eq!(put.status, 409);
    assert_eq!(put.code(), "ALREADY_SUBMITTED");
    // Reading still works, and a submitted exam can be opened again by a new attempt.
    assert_eq!(room.api.content_of(room.caller, &room.id).await.status, 200);
    assert_eq!(
        room.api.get_annotations(room.caller, &room.id).await.status,
        200
    );
    let status = room.api.status_of(room.caller, &room.id).await.json();
    assert_eq!(status["state"], "submitted");
    assert!(status["submitted_at"].is_string());
    assert_eq!(room.api.open_exam_reply(room.caller).await.status, 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_when_b_claims_a_gets_409() {
    let room = room().await;
    let first = room.op(0, 1, json!("alpha"));
    room.api
        .save(room.caller, &room.id, &room.token, &[first])
        .await;
    let notes = json!([{
        "id": Uuid::now_v7(), "kind": "highlight", "question_id": room.questions[0],
        "start": 0, "end": 4
    }]);
    let saved = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 0, &notes)
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let b = room
        .api
        .claim(room.caller, &room.id, "Safari on iPad")
        .await;
    assert_eq!(b.status, 200, "{}", b.text());
    let b = b.json();
    assert_ne!(b["lease_token"], room.token);
    assert_eq!(b["state"], "sound_check");
    assert_eq!(b["version"], 1);
    assert_eq!(
        b["responses"],
        json!([{"question_id": room.questions[0], "value": "alpha", "seq": 1}])
    );
    assert_eq!(b["annotations"]["version"], 1);
    assert_eq!(b["annotations"]["items"], notes);
    let status = room.api.status_of(room.caller, &room.id).await.json();
    assert_eq!(status["lease"]["device_name"], "Safari on iPad");
    let late = room.op(1, 2, json!("beta"));
    let a_save = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            std::slice::from_ref(&late),
        )
        .await;
    assert_eq!(a_save.status, 409);
    assert_eq!(a_save.code(), "ATTEMPT_LEASE_LOST");
    let a_put = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 1, &json!([]))
        .await;
    assert_eq!(a_put.status, 409);
    assert_eq!(a_put.code(), "ATTEMPT_LEASE_LOST");
    assert_eq!(room.rows("SELECT count(*) FROM attempt_ops").await, 1);
    let b_token = b["lease_token"].as_str().unwrap();
    let b_save = room
        .api
        .save(
            room.caller,
            &room.id,
            b_token,
            &[room.op(1, 2, json!("gamma"))],
        )
        .await;
    assert_eq!(b_save.status, 200);
    // Nothing of A is lost: the unsent op goes through sync.
    let pushed = room
        .api
        .sync(
            room.caller,
            &[json!({"attempt_id": room.id, "ops": [late]})],
        )
        .await;
    assert_eq!(pushed.json()["items"][0]["status"], "ok");
    // A token that is not ours, or no token, is the same lost lease.
    for bad in ["", "ls_nope", "x"] {
        let reply = room
            .api
            .save(room.caller, &room.id, bad, &[room.op(3, 9, json!("z"))])
            .await;
        assert_eq!(reply.status, 409, "{bad}");
        assert_eq!(reply.code(), "ATTEMPT_LEASE_LOST");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_two_tabs_of_one_machine_each_need_a_claim() {
    let room = room().await;
    let one = room
        .api
        .claim(room.caller, &room.id, "Chrome on a desk")
        .await
        .json();
    let two = room
        .api
        .claim(room.caller, &room.id, "Chrome on a desk")
        .await
        .json();
    let (first, second) = (
        one["lease_token"].as_str().unwrap().to_owned(),
        two["lease_token"].as_str().unwrap().to_owned(),
    );
    assert_ne!(first, second);
    let dead = room
        .api
        .save(room.caller, &room.id, &first, &[room.op(0, 1, json!("a"))])
        .await;
    assert_eq!(dead.status, 409);
    assert_eq!(dead.code(), "ATTEMPT_LEASE_LOST");
    let alive = room
        .api
        .save(room.caller, &room.id, &second, &[room.op(0, 1, json!("a"))])
        .await;
    assert_eq!(alive.status, 200);
    // The token of the creation is dead too.
    let created = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            &[room.op(1, 2, json!("a"))],
        )
        .await;
    assert_eq!(created.status, 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_ten_concurrent_claims_leave_one_valid_token() {
    let room = room().await;
    let handles: Vec<_> = (0..10)
        .map(|n| {
            let api = room.api.clone();
            let (caller, id) = (room.caller, room.id.clone());
            tokio::spawn(async move { api.claim(caller, &id, &format!("Tab {n}")).await })
        })
        .collect();
    let mut tokens = Vec::new();
    for handle in handles {
        let reply = handle.await.unwrap();
        assert_eq!(reply.status, 200, "{}", reply.text());
        tokens.push(reply.json()["lease_token"].as_str().unwrap().to_owned());
    }
    let mut working = 0;
    for (index, token) in tokens.iter().enumerate() {
        let reply = room
            .api
            .save(
                room.caller,
                &room.id,
                token,
                &[room.op(0, i64::try_from(index).unwrap() + 1, json!("a"))],
            )
            .await;
        match reply.status {
            200 => working += 1,
            409 => assert_eq!(reply.code(), "ATTEMPT_LEASE_LOST"),
            other => panic!("{other}"),
        }
    }
    assert_eq!(working, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_a_tab_that_lost_the_lease_pushes_through_sync() {
    let room = room().await;
    let unsent = [
        room.op(0, 1, json!("a")),
        room.op(1, 2, json!("b")),
        room.op(2, 3, json!("c")),
    ];
    room.api.claim(room.caller, &room.id, "Other").await;
    let lost = room
        .api
        .save(room.caller, &room.id, &room.token, &unsent)
        .await;
    assert_eq!(lost.status, 409);
    let missing = Uuid::now_v7();
    let reply = room
        .api
        .sync(
            room.caller,
            &[
                json!({"attempt_id": room.id, "ops": unsent}),
                json!({"attempt_id": missing, "ops": [room.op(0, 1, json!("a"))]}),
            ],
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["items"][0]["status"], "ok");
    assert_eq!(body["items"][0]["applied"].as_array().unwrap().len(), 3);
    assert_eq!(body["items"][0]["version"], 3);
    assert_eq!(
        body["items"][1],
        json!({"attempt_id": missing, "status": "not_found", "applied": [], "rejected": []})
    );
    // Same ops again: still applied, nothing grows.
    let again = room
        .api
        .sync(
            room.caller,
            &[json!({"attempt_id": room.id, "ops": unsent})],
        )
        .await;
    assert_eq!(again.json()["items"][0]["version"], 3);
    assert_eq!(room.rows("SELECT count(*) FROM attempt_ops").await, 3);
    // Body-level problems fail the whole request.
    let bad = room
        .api
        .sync(room.caller, &[json!({"attempt_id": "no", "ops": unsent})])
        .await;
    assert_eq!(bad.status, 422);
    let empty = room.api.sync(room.caller, &[]).await;
    assert_eq!(empty.status, 422);
    let items: Vec<Value> = (0..21)
        .map(|_| json!({"attempt_id": room.id, "ops": [room.op(0, 1, json!("a"))]}))
        .collect();
    assert_eq!(room.api.sync(room.caller, &items).await.status, 422);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r05_annotations_version_and_412() {
    let room = room().await;
    let item = |question: usize, start: u64, end: u64| {
        json!({
            "id": Uuid::now_v7(), "kind": "highlight",
            "question_id": room.questions[question], "start": start, "end": end
        })
    };
    let first = json!([item(0, 1, 5)]);
    let one = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 0, &first)
        .await;
    assert_eq!(one.status, 200, "{}", one.text());
    assert_eq!(one.json(), json!({"items": first, "version": 1}));
    let stale = room
        .api
        .put_annotations(
            room.caller,
            &room.id,
            &room.token,
            0,
            &json!([item(1, 0, 1)]),
        )
        .await;
    assert_eq!(stale.status, 412);
    assert_eq!(stale.code(), "ANNOTATIONS_OUTDATED");
    assert_eq!(
        room.api.get_annotations(room.caller, &room.id).await.json(),
        json!({"items": first, "version": 1})
    );
    let second = json!([
        item(0, 1, 5),
        json!({
            "id": Uuid::now_v7(), "kind": "note", "question_id": room.questions[3], "text": "check"
        })
    ]);
    let two = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 1, &second)
        .await;
    assert_eq!(two.status, 200);
    assert_eq!(two.json()["version"], 2);
    let many: Vec<Value> = (0..501).map(|_| item(0, 0, 1)).collect();
    let too_many = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 2, &json!(many))
        .await;
    assert_eq!(too_many.status, 422);
    let unknown = json!([{
        "id": Uuid::now_v7(), "kind": "highlight", "question_id": Uuid::now_v7(), "start": 0, "end": 1
    }]);
    let unknown = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 2, &unknown)
        .await;
    assert_eq!(unknown.status, 422);
    assert_eq!(unknown.json()["errors"][0]["field"], "items[0].question_id");
    let backwards = room
        .api
        .put_annotations(
            room.caller,
            &room.id,
            &room.token,
            2,
            &json!([item(0, 9, 2)]),
        )
        .await;
    assert_eq!(backwards.status, 422);
    let last = room.api.get_annotations(room.caller, &room.id).await.json();
    assert_eq!(last, json!({"items": second, "version": 2}));
    // Highlights of two tabs: only the holder writes.
    let other = room.api.claim(room.caller, &room.id, "Other").await.json();
    let lost = room
        .api
        .put_annotations(room.caller, &room.id, &room.token, 2, &json!([]))
        .await;
    assert_eq!(lost.status, 409);
    assert_eq!(other["annotations"]["version"], 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_user_b_gets_404_for_every_attempt_call_of_user_a() {
    let room = room().await;
    let stranger = Caller::new();
    let own = room.op(0, 1, json!("mine"));
    room.api
        .save(room.caller, &room.id, &room.token, &[own])
        .await;
    let unknown = Uuid::now_v7().to_string();
    let op = room.op(1, 1, json!("theirs"));
    let call = |attempt: String| {
        let api = room.api.clone();
        let (token, op) = (room.token.clone(), op.clone());
        async move {
            vec![
                api.status_of(stranger, &attempt).await,
                api.content_of(stranger, &attempt).await,
                api.claim(stranger, &attempt, "Chrome").await,
                api.save(stranger, &attempt, &token, &[op]).await,
                api.get_annotations(stranger, &attempt).await,
                api.put_annotations(stranger, &attempt, &token, 0, &json!([]))
                    .await,
            ]
        }
    };
    let foreign = call(room.id.clone()).await;
    let missing = call(unknown).await;
    for (theirs, none) in foreign.iter().zip(&missing) {
        assert_eq!(theirs.status, 404, "{}", theirs.text());
        assert_eq!(theirs.without_trace(), none.without_trace());
        assert!(!theirs.text().contains(&room.token));
        assert!(!theirs.text().contains(&room.caller.user_id.to_string()));
    }
    let not_an_id = room
        .api
        .call(stranger, get("/api/v1/attempts/not-a-uuid"))
        .await;
    assert_eq!(not_an_id.status, 404);
    let sync = room
        .api
        .sync(stranger, &[json!({"attempt_id": room.id, "ops": [op]})])
        .await;
    assert_eq!(sync.status, 200);
    assert_eq!(
        sync.json()["items"][0],
        json!({"attempt_id": room.id, "status": "not_found", "applied": [], "rejected": []})
    );
    assert_eq!(room.rows("SELECT count(*) FROM attempt_ops").await, 1);
    // A's attempt and token are untouched.
    let again = room
        .api
        .save(
            room.caller,
            &room.id,
            &room.token,
            &[room.op(2, 5, json!("ok"))],
        )
        .await;
    assert_eq!(again.status, 200);
    // B's own exam is not blocked by A's.
    assert_eq!(room.api.open_exam_reply(stranger).await.status, 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r01_a_claim_sent_again_with_its_key_gives_the_same_token() {
    let api = Api::new().await;
    let caller = Caller::new();
    let section = Uuid::now_v7();
    api.serve_snapshot(section);
    let create_key = Uuid::now_v7();
    let created = api
        .call(
            caller,
            support::create_request(section, "Chrome").key(create_key),
        )
        .await
        .json();
    let id = created["id"].as_str().unwrap().to_owned();
    let claim_key = Uuid::now_v7();
    let claim = || {
        support::post(&format!("/api/v1/attempts/{id}/claim"))
            .key(claim_key)
            .json(&json!({"device_name": "Safari"}))
    };
    let first = api.call(caller, claim()).await;
    let second = api.call(caller, claim()).await;
    assert_eq!(first.status, 200);
    assert_eq!(second.json()["lease_token"], first.json()["lease_token"]);
    // Another claim kills the older token, and the stored replies that held it are forgotten.
    let newer = api.claim(caller, &id, "Edge").await.json();
    assert_ne!(newer["lease_token"], first.json()["lease_token"]);
    let stored: Vec<String> =
        sqlx::query_scalar("SELECT body::text FROM idempotency_keys WHERE body IS NOT NULL")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    let all = stored.join("\n");
    assert!(!all.contains(created["lease_token"].as_str().unwrap()));
    assert!(!all.contains(first.json()["lease_token"].as_str().unwrap()));
    assert!(all.contains(newer["lease_token"].as_str().unwrap()));
    // The create key now meets the open exam, which the room continues with a claim.
    let again = api
        .call(
            caller,
            support::create_request(section, "Chrome").key(create_key),
        )
        .await;
    assert_eq!(again.status, 409);
    assert_eq!(again.json()["attempt_id"], created["id"]);
}
