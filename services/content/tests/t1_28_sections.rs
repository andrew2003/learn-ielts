#![cfg(test)]

mod support;

use content::domain::answers::Source;
use content::domain::tree::{AnswerGroup, AnswerOrder};
use content::store::tree::answer_history;
use serde_json::{Value, json};
use support::{Api, Caller, SeedTest, TreeSpec, listening_content, op_id, question_of};
use uuid::Uuid;

struct Fixture {
    api: Api,
    owner: Caller,
    import: Uuid,
    version: Uuid,
}

async fn fixture(spec: &TreeSpec) -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let import = api.import_in_preview(owner).await;
    let mut seed = SeedTest::new("Draft", spec);
    seed.import_id = Some(import);
    let version = api.seed_draft(owner.user_id, &seed).await.version_id;
    // Rows seeded above are stamped with the real clock; later edits must sort after them.
    api.clock.advance(60);
    Fixture {
        api,
        owner,
        import,
        version,
    }
}

fn etag(reply: &support::Reply) -> String {
    reply.header("etag").expect("an ETag header")
}

fn set_answer(question: i64, accepted: &[&str]) -> Value {
    json!({"op": "set_answer", "op_id": op_id(), "question": question, "accepted": accepted})
}

async fn journal_rows(fx: &Fixture) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM section_edit_log WHERE section_version_id = $1")
        .bind(fx.version)
        .fetch_one(&fx.api.db.pool)
        .await
        .unwrap()
}

async fn revision(fx: &Fixture) -> i32 {
    sqlx::query_scalar("SELECT revision FROM section_versions WHERE id = $1")
        .bind(fx.version)
        .fetch_one(&fx.api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f01_r08_user_answer_wins_and_undo_brings_the_old_one_back() {
    let fx = fixture(&TreeSpec {
        both: vec![5],
        ..TreeSpec::default()
    })
    .await;
    let read = fx.api.section_get(fx.owner, fx.import, "listening").await;
    assert_eq!(read.status, 200, "{}", read.text());
    assert_eq!(etag(&read), "W/\"1\"");
    let before = question_of(&read.json(), 5);
    assert_eq!(before["answers"]["effective"]["source"], "original");
    assert_eq!(before["answers"]["effective"]["accepted"], json!(["a5"]));
    assert_eq!(before["answers"]["ai"]["accepted"], json!(["ai5"]));
    assert_eq!(before["answers"]["user"], Value::Null);

    let edited = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&etag(&read)),
            &json!([set_answer(5, &["mine"])]),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    assert_eq!(etag(&edited), "W/\"2\"");
    assert_eq!(edited.json()["revision"], 2);
    let after = question_of(&edited.json(), 5);
    assert_eq!(after["answers"]["effective"]["source"], "user");
    assert_eq!(after["answers"]["effective"]["accepted"], json!(["mine"]));
    assert_eq!(after["answers"]["user"]["accepted"], json!(["mine"]));
    assert_eq!(after["answers"]["ai"]["accepted"], json!(["ai5"]));

    let undone = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    assert_eq!(undone.status, 200, "{}", undone.text());
    assert_eq!(etag(&undone), "W/\"3\"");
    let back = question_of(&undone.json(), 5);
    assert_eq!(back["answers"]["effective"]["source"], "original");
    assert_eq!(back["answers"]["effective"]["accepted"], json!(["a5"]));
    assert_eq!(back["answers"]["user"], Value::Null);

    let history = answer_history(&fx.api.db.pool, fx.owner.user_id, fx.version, 5)
        .await
        .unwrap();
    let sources: Vec<Source> = history.iter().map(|row| row.source).collect();
    assert_eq!(sources, [Source::Original, Source::Ai, Source::User]);
    assert!(history[0].superseded_at.is_none() && history[1].superseded_at.is_none());
    assert!(history[2].superseded_at.is_some());
    assert_eq!(history[2].accepted, ["mine"]);
    assert_eq!(journal_rows(&fx).await, 1);
}

#[tokio::test]
async fn f01_r08_second_edit_then_two_undos_walk_back() {
    let fx = fixture(&TreeSpec::default()).await;
    let mut tag = etag(&fx.api.section_get(fx.owner, fx.import, "listening").await);
    for text in ["first", "second"] {
        let reply = fx
            .api
            .section_patch(
                fx.owner,
                fx.import,
                "listening",
                Some(&tag),
                &json!([set_answer(9, &[text])]),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        tag = etag(&reply);
    }
    assert_eq!(tag, "W/\"3\"");

    let one = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    let q = question_of(&one.json(), 9);
    assert_eq!(q["answers"]["effective"]["source"], "user");
    assert_eq!(q["answers"]["effective"]["accepted"], json!(["first"]));
    let two = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    let q = question_of(&two.json(), 9);
    assert_eq!(q["answers"]["effective"]["source"], "original");
    assert_eq!(q["answers"]["user"], Value::Null);
    assert_eq!(etag(&two), "W/\"5\"");

    let three = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    assert_eq!(three.status, 409);
    assert_eq!(three.code(), "NOTHING_TO_UNDO");
    assert_eq!(revision(&fx).await, 5);

    let history = answer_history(&fx.api.db.pool, fx.owner.user_id, fx.version, 9)
        .await
        .unwrap();
    assert_eq!(history.len(), 4, "no row is ever deleted");
    assert!(history[1..].iter().all(|row| row.superseded_at.is_some()));
}

#[tokio::test]
async fn f01_r03_stale_if_match_is_412_and_nothing_is_written() {
    let fx = fixture(&TreeSpec::default()).await;
    let first = fx.api.section_get(fx.owner, fx.import, "listening").await;
    let old = etag(&first);
    let moved = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&old),
            &json!([set_answer(1, &["one"])]),
        )
        .await;
    assert_eq!(moved.status, 200);

    let stale = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&old),
            &json!([set_answer(2, &["two"])]),
        )
        .await;
    assert_eq!(stale.status, 412, "{}", stale.text());
    assert_eq!(stale.code(), "PRECONDITION_FAILED");
    let garbage = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some("nonsense"),
            &json!([set_answer(2, &["two"])]),
        )
        .await;
    assert_eq!(garbage.status, 412);
    let missing = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            None,
            &json!([set_answer(2, &["two"])]),
        )
        .await;
    assert_eq!(missing.status, 400, "{}", missing.text());
    assert_eq!(journal_rows(&fx).await, 1);

    let current = etag(&moved);
    let bad = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&current),
            &json!([set_answer(3, &["three"]), set_answer(99, &["x"])]),
        )
        .await;
    assert_eq!(bad.status, 422, "{}", bad.text());
    assert_eq!(bad.json()["errors"][0]["field"], "ops[1].question");
    assert_eq!(bad.json()["errors"][0]["code"], "QUESTION_NOT_FOUND");
    let read = fx.api.section_get(fx.owner, fx.import, "listening").await;
    assert_eq!(etag(&read), current, "a refused request keeps the revision");
    let q3 = question_of(&read.json(), 3);
    assert_eq!(
        q3["answers"]["user"],
        Value::Null,
        "the first op was rolled back"
    );
    assert_eq!(journal_rows(&fx).await, 1);
    let without_weak_mark = current.trim_start_matches("W/").to_owned();
    let ok = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&without_weak_mark),
            &json!([set_answer(3, &["three"])]),
        )
        .await;
    assert_eq!(ok.status, 200, "an ETag is accepted with or without W/");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f01_r03_two_patches_at_once_apply_one_and_refuse_the_other() {
    let fx = fixture(&TreeSpec::default()).await;
    let read = fx.api.section_get(fx.owner, fx.import, "listening").await;
    let tag = etag(&read);
    let first_ops = json!([set_answer(1, &["left"])]);
    let second_ops = json!([set_answer(2, &["right"])]);
    let (a, b) = tokio::join!(
        fx.api
            .section_patch(fx.owner, fx.import, "listening", Some(&tag), &first_ops),
        fx.api
            .section_patch(fx.owner, fx.import, "listening", Some(&tag), &second_ops),
    );
    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 412], "{} / {}", a.text(), b.text());
    assert_eq!(revision(&fx).await, 2);
    assert_eq!(journal_rows(&fx).await, 1);
}

#[tokio::test]
async fn f01_r03_same_idempotency_key_replays_and_same_op_id_is_skipped() {
    let fx = fixture(&TreeSpec::default()).await;
    let tag = etag(&fx.api.section_get(fx.owner, fx.import, "listening").await);
    let op = set_answer(4, &["once"]);
    let key = Uuid::now_v7();
    let first = fx
        .api
        .section_patch_keyed(
            fx.owner,
            fx.import,
            "listening",
            Some(&tag),
            &json!([op.clone()]),
            key,
        )
        .await;
    assert_eq!(first.status, 200);
    let replay = fx
        .api
        .section_patch_keyed(
            fx.owner,
            fx.import,
            "listening",
            Some(&tag),
            &json!([op.clone()]),
            key,
        )
        .await;
    assert_eq!(replay.status, 200);
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(replay.json(), first.json());
    assert_eq!(journal_rows(&fx).await, 1);
    assert_eq!(revision(&fx).await, 2);

    let again = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some("W/\"2\""),
            &json!([op.clone()]),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(etag(&again), "W/\"2\"", "a skipped op keeps the revision");
    assert_eq!(journal_rows(&fx).await, 1);
    let history = answer_history(&fx.api.db.pool, fx.owner.user_id, fx.version, 4)
        .await
        .unwrap();
    assert_eq!(history.len(), 2);

    let twice = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some("W/\"2\""),
            &json!([
                {"op": "set_answer", "op_id": "0192f2a0-0000-7000-8000-000000000009", "question": 6, "accepted": ["x"]},
                {"op": "set_answer", "op_id": "0192f2a0-0000-7000-8000-000000000009", "question": 7, "accepted": ["y"]},
            ]),
        )
        .await;
    assert_eq!(twice.status, 422);
    assert_eq!(twice.code(), "DUPLICATE_OP");
    assert_eq!(twice.json()["errors"][0]["field"], "ops[1].op_id");
    assert_eq!(journal_rows(&fx).await, 1);
}

#[tokio::test]
async fn f01_r03_ops_not_built_yet_and_unknown_ops_are_refused() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let import = api.import_in_preview(owner).await;
    let mut content = listening_content(&TreeSpec::default(), &[]);
    content.answer_groups.push(AnswerGroup {
        questions: vec![3, 4],
        accepted_set: vec!["x".to_owned(), "y".to_owned()],
        order: AnswerOrder::Any,
    });
    for group in &mut content.groups {
        for question in &mut group.questions {
            if question.number == 3 || question.number == 4 {
                question.answers[0].answer_group = Some(0);
            }
        }
    }
    let spec = TreeSpec::default();
    let mut seed = SeedTest::new("Grouped", &spec);
    seed.import_id = Some(import);
    api.seed_content(owner.user_id, &seed, &content, Vec::new())
        .await;
    let tag = "W/\"1\"";
    let patch = |ops: Value| {
        let api = &api;
        async move {
            api.section_patch(owner, import, "listening", Some(tag), &ops)
                .await
        }
    };

    for op in [
        json!({"op": "set_audio_cut", "op_id": op_id(), "part": 1, "start_ms": 1, "end_ms": 5}),
        json!({"op": "insert_silence", "op_id": op_id(), "part": 1, "at_ms": 1, "duration_ms": 5}),
    ] {
        let reply = patch(json!([op])).await;
        assert_eq!(reply.status, 422, "{}", reply.text());
        assert_eq!(reply.code(), "NOT_AVAILABLE");
        assert_eq!(reply.json()["errors"][0]["field"], "ops[0].op");
        assert_eq!(reply.json()["errors"][0]["code"], "NOT_AVAILABLE");
    }
    let unknown = patch(json!([{"op": "nope", "op_id": op_id()}])).await;
    assert_eq!(
        (unknown.status, unknown.code().as_str()),
        (422, "UNKNOWN_OP")
    );
    let missing = patch(json!([set_answer(77, &["x"])])).await;
    assert_eq!(
        (missing.status, missing.code().as_str()),
        (422, "QUESTION_NOT_FOUND")
    );
    let grouped = patch(json!([set_answer(3, &["x"])])).await;
    assert_eq!(
        (grouped.status, grouped.code().as_str()),
        (422, "ANSWER_GROUPED")
    );
    assert_eq!(grouped.json()["errors"][0]["field"], "ops[0].question");
    let many = vec!["v"; 21];
    let too_many = patch(json!([set_answer(1, &many)])).await;
    assert_eq!(too_many.status, 422);
    assert_eq!(too_many.json()["errors"][0]["field"], "ops[0].accepted");
    let none = patch(json!([])).await;
    assert_eq!(none.status, 422);
    let revision: i32 = sqlx::query_scalar("SELECT max(revision) FROM section_versions")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(revision, 1, "nothing was written");
    let stuck = api.section_get(owner, import, "listening").await.json();
    assert_eq!(
        question_of(&stuck, 3)["answers"]["effective"]["group"]["questions"],
        json!([3, 4])
    );
}

#[tokio::test]
async fn f01_r03_section_is_409_before_preview_and_404_after_complete_or_for_other_skills() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let import = api.import_in_preview(owner).await;
    sqlx::query("UPDATE imports SET state = 'recognized' WHERE id = $1")
        .bind(import)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let early = api.section_get(owner, import, "listening").await;
    assert_eq!((early.status, early.code().as_str()), (409, "NOT_READY"));
    let early_edit = api
        .section_patch(
            owner,
            import,
            "listening",
            Some("W/\"1\""),
            &json!([set_answer(1, &["x"])]),
        )
        .await;
    assert_eq!(early_edit.status, 409);
    assert_eq!(
        api.section_undo(owner, import, "listening").await.status,
        409
    );
    for state in ["failed", "rejected"] {
        sqlx::query("UPDATE imports SET state = $2 WHERE id = $1")
            .bind(import)
            .bind(state)
            .execute(&api.db.pool)
            .await
            .unwrap();
        assert_eq!(
            api.section_get(owner, import, "listening").await.status,
            409,
            "{state}"
        );
    }

    sqlx::query("UPDATE imports SET state = 'preview' WHERE id = $1")
        .bind(import)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let spec = TreeSpec::default();
    let mut seed = SeedTest::new("Draft", &spec);
    seed.import_id = Some(import);
    api.seed_draft(owner.user_id, &seed).await;
    assert_eq!(
        api.section_get(owner, import, "listening").await.status,
        200
    );
    let reading = api.section_get(owner, import, "reading").await;
    assert_eq!(
        (reading.status, reading.code().as_str()),
        (404, "NOT_FOUND")
    );
    assert_eq!(api.section_get(owner, import, "dancing").await.status, 404);
    assert_eq!(api.section_undo(owner, import, "reading").await.status, 404);
    assert_eq!(
        api.section_get(owner, Uuid::now_v7(), "listening")
            .await
            .status,
        404
    );

    let done = api
        .complete_import(owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(
        api.section_get(owner, import, "listening").await.status,
        404
    );
    let late = api
        .section_patch(
            owner,
            import,
            "listening",
            Some("W/\"1\""),
            &json!([set_answer(1, &["x"])]),
        )
        .await;
    assert_eq!(late.status, 404);
    assert_eq!(
        api.section_undo(owner, import, "listening").await.status,
        404
    );
}

#[tokio::test]
async fn f01_r03_preview_warnings_list_flags_missing_and_unanswered() {
    let fx = fixture(&TreeSpec {
        flagged: vec![2],
        missing: vec![37],
        unanswered: vec![5],
        ..TreeSpec::default()
    })
    .await;
    let read = fx.api.section_get(fx.owner, fx.import, "listening").await;
    let body = read.json();
    assert_eq!(
        body["warnings"],
        json!([
            {"code": "NEEDS_CHECK_OCR", "question": 2},
            {"code": "NO_ANSWER", "question": 5},
            {"code": "MISSING_QUESTION", "question": 37},
        ])
    );
    assert_eq!(question_of(&body, 5)["answers"]["effective"], Value::Null);
    assert_eq!(body["parts"].as_array().unwrap().len(), 4);
    assert_eq!(body["parts"][0]["playback"]["source_duration_ms"], 60_000);
    assert_eq!(
        body["parts"][0]["playback"]["segments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let clear =
        json!({"op": "clear_flag", "op_id": op_id(), "question": 2, "flag": "NEEDS_CHECK_OCR"});
    let cleared = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&etag(&read)),
            &json!([clear]),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.text());
    assert_eq!(etag(&cleared), "W/\"2\"");
    assert_eq!(cleared.json()["warnings"].as_array().unwrap().len(), 2);
    assert_eq!(question_of(&cleared.json(), 2)["flags"], json!([]));

    let nothing =
        json!({"op": "clear_flag", "op_id": op_id(), "question": 2, "flag": "NEEDS_CHECK_OCR"});
    let same = fx
        .api
        .section_patch(
            fx.owner,
            fx.import,
            "listening",
            Some(&etag(&cleared)),
            &json!([nothing]),
        )
        .await;
    assert_eq!(same.status, 200);
    assert_eq!(etag(&same), "W/\"2\"", "a flag that is not set is a no-op");
    assert_eq!(journal_rows(&fx).await, 1);

    let undone = fx.api.section_undo(fx.owner, fx.import, "listening").await;
    assert_eq!(undone.json()["warnings"], body["warnings"]);
    assert_eq!(etag(&undone), "W/\"3\"");
}

/// Waits until some statement of the database waits for a row lock.
async fn wait_for_a_lock_wait(pool: &sqlx::PgPool) {
    for _ in 0..2_000 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    panic!("no statement waited for a lock");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f01_r03_an_edit_waits_for_the_row_lock_and_checks_the_revision_after_it() {
    let fx = fixture(&TreeSpec::default()).await;
    let read = fx.api.section_get(fx.owner, fx.import, "listening").await;
    let tag = etag(&read);
    assert_eq!(tag, "W/\"1\"");

    // Somebody else holds the row and is about to move the revision.
    let mut other = fx.api.db.pool.begin().await.unwrap();
    sqlx::query("UPDATE section_versions SET revision = revision + 1 WHERE id = $1")
        .bind(fx.version)
        .execute(&mut *other)
        .await
        .unwrap();
    let ops = json!([set_answer(1, &["late"])]);
    let patch = fx
        .api
        .section_patch(fx.owner, fx.import, "listening", Some(&tag), &ops);
    let release = async {
        wait_for_a_lock_wait(&fx.api.db.pool).await;
        other.commit().await.unwrap();
    };
    let (reply, ()) = tokio::join!(patch, release);
    assert_eq!(reply.status, 412, "{}", reply.text());
    assert_eq!(revision(&fx).await, 2);
    assert_eq!(journal_rows(&fx).await, 0);
}
