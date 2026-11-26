#![cfg(test)]

mod support;

use content::domain::flow::{ImportKind, Step};
use content::store::imports::{
    NewImport, Outcome, Recorded, StepReport, create_import, record_step_result_by_worker,
};
use serde_json::{Value, json};
use support::{Api, Caller, bytes_with_head, common_hash, delete, get, post, put, sha};
use uuid::Uuid;

const MP3_HEAD: &[u8] = b"ID3\x04\x00\x00\x00\x00\x00\x00";

struct Book {
    id: String,
    pdf: Uuid,
    audio: Uuid,
}

fn path(id: &str, tail: &str) -> String {
    format!("/api/v1/imports/{id}{tail}")
}

async fn book_import(api: &Api, owner: Caller, seed: u8) -> Book {
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "book.pdf", &sha(seed))
        .await;
    let audio = api
        .db
        .insert_file(
            owner.user_id,
            "audio",
            "mp3",
            "audio1.mp3",
            &sha(seed + 100),
        )
        .await;
    let reply = api.create_import(owner, "book", &[pdf, audio]).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    Book {
        id: reply.json()["id"].as_str().unwrap().to_owned(),
        pdf,
        audio,
    }
}

/// The book is detected, test 1 is chosen and recognised; the next step is `transcribed`.
async fn up_to_recognized(api: &Api, owner: Caller, book: &Book) {
    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    api.finish(&book.id, Step::TestsDetected).await;
    let chosen = api
        .post_json(
            owner,
            &path(&book.id, "/select-tests"),
            &json!({"tests": [1]}),
        )
        .await;
    assert_eq!(chosen.status, 202, "{}", chosen.text());
    api.finish(&book.id, Step::Recognized).await;
}

async fn all_done(api: &Api, owner: Caller, book: &Book) {
    up_to_recognized(api, owner, book).await;
    api.finish(&book.id, Step::Transcribed).await;
    api.finish(&book.id, Step::Aligned).await;
}

fn step_status(state: &Value, name: &str) -> String {
    state["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["name"] == name)
        .map(|step| step["status"].as_str().unwrap().to_owned())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_book_import_starts_with_one_request_and_its_state_lists_every_step() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 1).await;
    let state = api.get_import(owner, &book.id).await;
    assert_eq!(state.status, 200);
    let body = state.json();
    assert_eq!(body["kind"], "book");
    assert_eq!(body["state"], "uploaded");
    assert_eq!(body["selected_tests"], json!([]));
    assert_eq!(body["sections"], json!({}));
    let names: Vec<&str> = body["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "checked",
            "paged",
            "tests_detected",
            "tests_selected",
            "recognized",
            "transcribed",
            "aligned",
            "preview"
        ]
    );
    assert_eq!(state.header("etag").as_deref(), Some("W/\"1\""));
    let requested = api.events("content.import.requested.v1").await;
    assert_eq!(requested.len(), 1);
    assert_eq!(requested[0]["step"], "checked");
    assert_eq!(requested[0]["attempt"], 1);
    assert_eq!(requested[0]["scope"], "");
    assert_eq!(requested[0]["import_id"], book.id.as_str());
    assert_eq!(requested[0]["input_hash"].as_str().unwrap().len(), 64);
    assert_eq!(
        requested[0]["inputs"]["file_ids"],
        json!([book.pdf, book.audio])
    );
    assert_eq!(requested[0]["inputs"]["tests"], json!([]));
    assert_eq!(requested[0]["inputs"]["audio_map"], json!([]));

    api.finish(&book.id, Step::Checked).await;
    let after = api.get_import(owner, &book.id).await;
    assert_eq!(after.json()["state"], "checked");
    assert_eq!(after.header("etag").as_deref(), Some("W/\"2\""));
    assert_eq!(api.requested("paged").await.len(), 1);
}

#[tokio::test]
async fn f01_r26_failed_transcript_step_retry_does_not_recognise_pages_again() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 2).await;
    up_to_recognized(&api, owner, &book).await;
    assert_eq!(api.requested("transcribed").await.len(), 1);

    let failed = api
        .report(
            &book.id,
            Step::Transcribed,
            Outcome::Failed {
                code: "STT_PROVIDER_DOWN".to_owned(),
                retryable: true,
            },
        )
        .await;
    assert_eq!(failed, Recorded::Applied);
    let state = api.get_import(owner, &book.id).await.json();
    assert_eq!(state["state"], "failed");
    let transcribed = state["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["name"] == "transcribed")
        .unwrap()
        .clone();
    assert_eq!(transcribed["status"], "failed");
    assert_eq!(transcribed["code"], "STT_PROVIDER_DOWN");
    assert_eq!(transcribed["retryable"], true);
    assert_eq!(
        api.requested("transcribed").await.len(),
        1,
        "a failure asks for nothing"
    );

    let before = api.event_count().await;
    let retried = api
        .post_json(
            owner,
            &path(&book.id, "/retry"),
            &json!({"step": "transcribed"}),
        )
        .await;
    assert_eq!(retried.status, 202, "{}", retried.text());
    assert_eq!(step_status(&retried.json(), "transcribed"), "pending");
    assert_eq!(api.step_status(&book.id, "transcribed").await, "pending");

    let transcribed_requests = api.requested("transcribed").await;
    assert_eq!(transcribed_requests.len(), 2);
    assert_eq!(transcribed_requests[1]["attempt"], 2);
    assert_eq!(
        api.requested("recognized").await.len(),
        1,
        "pages are not recognised again"
    );
    assert_eq!(api.requested("paged").await.len(), 1);
    let requested_total = api.events("content.import.requested.v1").await.len();
    assert_eq!(
        requested_total, 6,
        "checked, paged, tests_detected, recognized, transcribed x2"
    );
    let new_events = api.event_count().await - before;
    assert_eq!(new_events, 2, "one request and one progress event");

    api.finish(&book.id, Step::Transcribed).await;
    assert_eq!(api.requested("aligned").await.len(), 1);
}

#[tokio::test]
async fn f01_r03_same_input_hash_means_no_second_run() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 3).await;
    up_to_recognized(&api, owner, &book).await;
    let first = api.get_import(owner, &book.id).await;
    let events = api.event_count().await;

    let (attempt, hash) = api.step_run(&book.id, "recognized").await;
    let again = api
        .report_run(
            &book.id,
            Step::Recognized,
            attempt,
            &hash,
            Outcome::Done {
                result: json!({"pages": 3}),
                output_hash: common_hash("recognized"),
                warnings: 0,
            },
        )
        .await;
    assert_eq!(again, Recorded::Ignored);
    let same = api
        .post_json(
            owner,
            &path(&book.id, "/select-tests"),
            &json!({"tests": [1]}),
        )
        .await;
    assert_eq!(same.status, 202);
    assert_eq!(api.event_count().await, events, "no new event");
    let second = api.get_import(owner, &book.id).await;
    assert_eq!(second.header("etag"), first.header("etag"));
    assert_eq!(second.json(), first.json());
    assert_eq!(api.requested("recognized").await.len(), 1);
}

#[tokio::test]
async fn f01_r03_changed_audio_map_makes_transcribed_and_aligned_stale_but_not_recognized() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 4).await;
    let map = |part: i32| json!({"items": [{"file_id": book.audio, "test": 1, "part": part}]});
    let first = api
        .put_json(owner, &path(&book.id, "/audio-map"), &map(1))
        .await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(first.json()["items"][0]["part"], 1);
    all_done(&api, owner, &book).await;
    let done = api.get_import(owner, &book.id).await.json();
    assert_eq!(done["state"], "preview");
    assert_eq!(step_status(&done, "preview"), "done");

    let transcribed_before = api.requested("transcribed").await.len();
    let changed = api
        .put_json(owner, &path(&book.id, "/audio-map"), &map(2))
        .await;
    assert_eq!(changed.status, 200);
    let after = api.get_import(owner, &book.id).await.json();
    assert_eq!(step_status(&after, "transcribed"), "pending");
    assert_eq!(step_status(&after, "aligned"), "pending");
    assert_eq!(step_status(&after, "preview"), "pending");
    assert_eq!(step_status(&after, "recognized"), "done");
    assert_eq!(
        api.requested("transcribed").await.len(),
        transcribed_before + 1
    );
    assert_eq!(api.requested("recognized").await.len(), 1);
    let last = api.requested("transcribed").await;
    assert_eq!(last.last().unwrap()["inputs"]["audio_map"][0]["part"], 2);

    let same = api
        .put_json(owner, &path(&book.id, "/audio-map"), &map(2))
        .await;
    assert_eq!(same.status, 200);
    assert_eq!(
        api.requested("transcribed").await.len(),
        transcribed_before + 1
    );
}

fn done(output: &str) -> Outcome {
    Outcome::Done {
        result: json!({"pages": 3}),
        output_hash: common_hash(output),
        warnings: 0,
    }
}

#[tokio::test]
async fn f01_r03_audio_map_changed_while_transcribed_runs_asks_again_and_ignores_the_old_result() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 40).await;
    let map = |part: i32| json!({"items": [{"file_id": book.audio, "test": 1, "part": part}]});
    let first = api
        .put_json(owner, &path(&book.id, "/audio-map"), &map(1))
        .await;
    assert_eq!(first.status, 200, "{}", first.text());
    up_to_recognized(&api, owner, &book).await;
    let progress = api
        .report(
            &book.id,
            Step::Transcribed,
            Outcome::Progress { percent: 30 },
        )
        .await;
    assert_eq!(progress, Recorded::Applied);
    assert_eq!(api.step_status(&book.id, "transcribed").await, "running");
    let (old_attempt, old_hash) = api.step_run(&book.id, "transcribed").await;
    assert_eq!(api.requested("transcribed").await.len(), 1);

    let changed = api
        .put_json(owner, &path(&book.id, "/audio-map"), &map(2))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    let requests = api.requested("transcribed").await;
    assert_eq!(requests.len(), 2, "asked again with the new map");
    assert_eq!(requests[1]["attempt"], 2);
    assert_eq!(requests[1]["inputs"]["audio_map"][0]["part"], 2);
    assert_ne!(requests[1]["input_hash"], requests[0]["input_hash"]);
    assert_eq!(api.step_status(&book.id, "transcribed").await, "pending");
    let progressed = api.events("content.import.progressed.v1").await;
    let last = progressed.last().unwrap();
    assert_eq!(last["step"], "transcribed");
    assert_eq!(last["status"], "pending");

    let events = api.event_count().await;
    let late = api
        .report_run(
            &book.id,
            Step::Transcribed,
            old_attempt,
            &old_hash,
            done("old transcript"),
        )
        .await;
    assert_eq!(late, Recorded::Ignored);
    assert_eq!(
        api.event_count().await,
        events,
        "the old run writes nothing"
    );
    assert_eq!(api.step_status(&book.id, "transcribed").await, "pending");

    let new = api
        .report(&book.id, Step::Transcribed, done("new transcript"))
        .await;
    assert_eq!(new, Recorded::Applied);
    assert_eq!(api.step_status(&book.id, "transcribed").await, "done");
    assert_eq!(api.requested("aligned").await.len(), 1);
    assert_eq!(api.requested("recognized").await.len(), 1);
}

#[tokio::test]
async fn f01_r03_tests_chosen_again_while_recognized_runs_asks_again_and_ignores_the_old_result() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 41).await;
    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    api.finish(&book.id, Step::TestsDetected).await;
    let choose = |tests: Value| {
        let api = &api;
        let id = book.id.clone();
        async move {
            api.post_json(owner, &path(&id, "/select-tests"), &json!({"tests": tests}))
                .await
        }
    };
    assert_eq!(choose(json!([1])).await.status, 202);
    api.report(
        &book.id,
        Step::Recognized,
        Outcome::Progress { percent: 50 },
    )
    .await;
    assert_eq!(api.step_status(&book.id, "recognized").await, "running");
    let (old_attempt, old_hash) = api.step_run(&book.id, "recognized").await;

    let again = choose(json!([1, 2])).await;
    assert_eq!(again.status, 202, "{}", again.text());
    let requests = api.requested("recognized").await;
    assert_eq!(requests.len(), 2, "asked again with the new choice");
    assert_eq!(requests[1]["attempt"], 2);
    assert_eq!(requests[1]["inputs"]["tests"], json!([1, 2]));

    let late = api
        .report_run(
            &book.id,
            Step::Recognized,
            old_attempt,
            &old_hash,
            done("test 1 only"),
        )
        .await;
    assert_eq!(late, Recorded::Ignored);
    assert_eq!(api.step_status(&book.id, "recognized").await, "pending");
    assert!(api.requested("transcribed").await.is_empty());

    let new = api
        .report(&book.id, Step::Recognized, done("tests 1 and 2"))
        .await;
    assert_eq!(new, Recorded::Applied);
    assert_eq!(api.step_status(&book.id, "recognized").await, "done");
    assert_eq!(api.requested("transcribed").await.len(), 1);
}

#[tokio::test]
async fn f01_r26_late_or_foreign_results_are_ignored() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 5).await;
    up_to_recognized(&api, owner, &book).await;
    api.report(
        &book.id,
        Step::Transcribed,
        Outcome::Failed {
            code: "STT_PROVIDER_DOWN".to_owned(),
            retryable: true,
        },
    )
    .await;
    let old_attempt = api.step_run(&book.id, "transcribed").await;
    api.post_json(
        owner,
        &path(&book.id, "/retry"),
        &json!({"step": "transcribed"}),
    )
    .await;
    let (new_attempt, hash) = api.step_run(&book.id, "transcribed").await;
    assert_eq!(new_attempt, old_attempt.0 + 1);
    let done = || Outcome::Done {
        result: json!({"pages": 1}),
        output_hash: common_hash("late"),
        warnings: 0,
    };
    let before = api.get_import(owner, &book.id).await;
    let events = api.event_count().await;

    let old = api
        .report_run(&book.id, Step::Transcribed, old_attempt.0, &hash, done())
        .await;
    assert_eq!(old, Recorded::Ignored, "an old attempt");
    let stale = api
        .report_run(
            &book.id,
            Step::Transcribed,
            new_attempt,
            &common_hash("another input"),
            done(),
        )
        .await;
    assert_eq!(stale, Recorded::Ignored, "a stale input hash");
    let early = api
        .report_run(&book.id, Step::Aligned, 1, &hash, done())
        .await;
    assert_eq!(early, Recorded::Ignored, "a step that was never asked for");

    let removed = api
        .send(api.as_user(delete(&path(&book.id, "")).fresh_key(), owner))
        .await;
    assert_eq!(removed.status, 204);
    let events_after_delete = api.event_count().await;
    let deleted = api
        .report_run(&book.id, Step::Transcribed, new_attempt, &hash, done())
        .await;
    assert_eq!(deleted, Recorded::Ignored, "a deleted import");
    let unknown = api
        .report_run(
            &Uuid::now_v7().to_string(),
            Step::Transcribed,
            1,
            &hash,
            done(),
        )
        .await;
    assert_eq!(unknown, Recorded::Ignored, "an import nobody has");
    assert_eq!(api.event_count().await, events_after_delete, "no event");
    assert_eq!(events_after_delete, events, "delete writes no event");
    assert_eq!(api.step_status(&book.id, "transcribed").await, "pending");
    assert_eq!(before.status, 200);
}

#[tokio::test]
async fn f01_r03_retry_of_a_step_that_did_not_fail_is_409_step_not_failed() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 6).await;
    api.finish(&book.id, Step::Checked).await;
    let retry = |body: Value| {
        let id = book.id.clone();
        let api = &api;
        async move { api.post_json(owner, &path(&id, "/retry"), &body).await }
    };
    for step in ["checked", "paged", "recognized"] {
        let reply = retry(json!({"step": step})).await;
        assert_eq!(reply.status, 409, "{step}: {}", reply.text());
        assert_eq!(reply.code(), "STEP_NOT_FAILED");
    }
    let unknown = retry(json!({"step": "nonsense"})).await;
    assert_eq!(unknown.status, 422);
    assert_eq!(unknown.json()["errors"][0]["field"], "step");
    assert_eq!(unknown.json()["errors"][0]["code"], "UNKNOWN_STEP");
    let skilled = retry(json!({"step": "checked", "skill": "listening"})).await;
    assert_eq!(skilled.status, 409);
    let bad_skill = retry(json!({"step": "checked", "skill": "cooking"})).await;
    assert_eq!(bad_skill.status, 422);
    assert_eq!(api.requested("checked").await.len(), 1);
}

#[tokio::test]
async fn f01_r13_select_tests_before_detection_is_409_and_unknown_number_is_422() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 7).await;
    let select = |tests: Value| {
        let id = book.id.clone();
        let api = &api;
        async move {
            api.post_json(owner, &path(&id, "/select-tests"), &json!({"tests": tests}))
                .await
        }
    };
    let early = select(json!([1])).await;
    assert_eq!(early.status, 409);
    assert_eq!(early.code(), "NOT_READY");
    let detected_early = api
        .send(api.as_user(get(&path(&book.id, "/detected-tests")), owner))
        .await;
    assert_eq!(detected_early.status, 409);
    assert_eq!(detected_early.code(), "NOT_READY");

    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    api.finish(&book.id, Step::TestsDetected).await;
    let listed = api
        .send(api.as_user(get(&path(&book.id, "/detected-tests")), owner))
        .await;
    assert_eq!(listed.status, 200);
    assert_eq!(listed.json()["items"].as_array().unwrap().len(), 4);
    assert_eq!(listed.json()["items"][0]["n"], 1);
    assert_eq!(
        listed.json()["items"][0]["skills"],
        json!(["listening", "reading"])
    );
    assert_eq!(listed.json()["items"][0]["audio_matched"], true);

    let unknown = select(json!([5])).await;
    assert_eq!(unknown.status, 422);
    assert_eq!(unknown.json()["errors"][0]["field"], "tests[0]");
    assert_eq!(unknown.json()["errors"][0]["code"], "NOT_DETECTED");
    let twice = select(json!([1, 1])).await;
    assert_eq!(twice.status, 422);
    assert_eq!(twice.json()["errors"][0]["field"], "tests[1]");
    let empty = select(json!([])).await;
    assert_eq!(empty.status, 422);
    let too_many = select(json!([1, 2, 3, 4, 5])).await;
    assert_eq!(too_many.status, 422);
    assert_eq!(api.requested("recognized").await.len(), 0);

    let ok = select(json!([1])).await;
    assert_eq!(ok.status, 202, "{}", ok.text());
    assert_eq!(ok.json()["selected_tests"], json!([1]));
    assert_eq!(api.requested("recognized").await.len(), 1);
    assert_eq!(
        api.requested("recognized").await[0]["inputs"]["tests"],
        json!([1])
    );
    let changed = select(json!([2, 1])).await;
    assert_eq!(changed.status, 202);
    assert_eq!(changed.json()["selected_tests"], json!([1, 2]));
    assert_eq!(
        api.requested("recognized").await.len(),
        2,
        "a new choice runs it again"
    );

    let test_import = {
        let pdf = api
            .db
            .insert_file(owner.user_id, "pdf", "pdf", "t.pdf", &sha(70))
            .await;
        let reply = api.create_import(owner, "test", &[pdf]).await;
        reply.json()["id"].as_str().unwrap().to_owned()
    };
    let not_a_book = api
        .post_json(
            owner,
            &path(&test_import, "/select-tests"),
            &json!({"tests": [1]}),
        )
        .await;
    assert_eq!(not_a_book.status, 422);
    assert_eq!(not_a_book.json()["errors"][0]["code"], "NOT_A_BOOK");
}

#[tokio::test]
async fn f01_r15_audio_map_duplicate_part_is_422_part_duplicated() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 8).await;
    let second = api
        .db
        .insert_file(owner.user_id, "audio", "mp3", "audio2.mp3", &sha(88))
        .await;
    // `second` is not part of the import yet: it is refused as a stranger.
    let stranger = api
        .put_json(
            owner,
            &path(&book.id, "/audio-map"),
            &json!({"items": [{"file_id": second, "test": 1, "part": 1}]}),
        )
        .await;
    assert_eq!(stranger.status, 422);
    assert_eq!(stranger.json()["errors"][0]["field"], "items[0].file_id");
    assert_eq!(stranger.json()["errors"][0]["code"], "NOT_IN_IMPORT");
    let pdf_as_audio = api
        .put_json(
            owner,
            &path(&book.id, "/audio-map"),
            &json!({"items": [{"file_id": book.pdf, "test": 1, "part": 1}]}),
        )
        .await;
    assert_eq!(pdf_as_audio.json()["errors"][0]["code"], "NOT_IN_IMPORT");

    let two_audio = {
        let pdf = api
            .db
            .insert_file(owner.user_id, "pdf", "pdf", "p.pdf", &sha(90))
            .await;
        let a = api
            .db
            .insert_file(owner.user_id, "audio", "mp3", "a.mp3", &sha(91))
            .await;
        let b = api
            .db
            .insert_file(owner.user_id, "audio", "mp3", "b.mp3", &sha(92))
            .await;
        let reply = api.create_import(owner, "book", &[pdf, a, b]).await;
        (reply.json()["id"].as_str().unwrap().to_owned(), a, b)
    };
    let (import, a, b) = two_audio;
    let good = api
        .put_json(
            owner,
            &path(&import, "/audio-map"),
            &json!({"items": [{"file_id": a, "test": 1, "part": 1}]}),
        )
        .await;
    assert_eq!(good.status, 200);
    let duplicated = api
        .put_json(
            owner,
            &path(&import, "/audio-map"),
            &json!({"items": [
                {"file_id": a, "test": 1, "part": 2},
                {"file_id": b, "test": 1, "part": 2},
            ]}),
        )
        .await;
    assert_eq!(duplicated.status, 422, "{}", duplicated.text());
    assert_eq!(duplicated.code(), "PART_DUPLICATED");
    assert_eq!(duplicated.json()["errors"][0]["field"], "items[1]");
    let kept: Vec<(Uuid, i32, i32)> = sqlx::query_as(
        "SELECT file_id, audio_test, audio_part FROM import_files \
         WHERE import_id = $1 AND audio_test IS NOT NULL",
    )
    .bind(Uuid::parse_str(&import).unwrap())
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(kept, [(a, 1, 1)], "the old map is kept");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f01_r32_duplicate_import_is_409_with_the_existing_id_and_two_at_once_make_one() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(10))
        .await;
    let first = api.create_import(owner, "test", &[pdf]).await;
    assert_eq!(first.status, 202);
    let first_id = first.json()["id"].as_str().unwrap().to_owned();
    let again = api.create_import(owner, "test", &[pdf]).await;
    assert_eq!(again.status, 409, "{}", again.text());
    assert_eq!(again.code(), "DUPLICATE_IMPORT");
    assert_eq!(again.json()["existing_import_id"], first_id.as_str());
    assert_eq!(
        again.header("content-type").as_deref(),
        Some("application/problem+json")
    );
    // The same file declared again by another upload is the same import.
    let copy = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "copy.pdf", &sha(10))
        .await;
    assert_eq!(api.create_import(owner, "test", &[copy]).await.status, 409);
    // Another kind of import of the same file is a different import.
    assert_eq!(api.create_import(owner, "book", &[pdf]).await.status, 202);

    let other = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "b.pdf", &sha(11))
        .await;
    let files = [other];
    let (a, b) = tokio::join!(
        api.create_import(owner, "test", &files),
        api.create_import(owner, "test", &files)
    );
    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [202, 409], "{} {}", a.text(), b.text());
    let loser = if a.status == 409 { &a } else { &b };
    let winner = if a.status == 202 { &a } else { &b };
    assert_eq!(loser.json()["existing_import_id"], winner.json()["id"]);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM imports WHERE deleted_at IS NULL")
            .await,
        3
    );

    let removed = api
        .send(api.as_user(delete(&path(&first_id, "")).fresh_key(), owner))
        .await;
    assert_eq!(removed.status, 204);
    let after = api.create_import(owner, "test", &[pdf]).await;
    assert_eq!(after.status, 202, "{}", after.text());
}

#[tokio::test]
async fn f01_r32_same_files_of_user_b_are_not_a_duplicate_import_for_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let file_a = api
        .db
        .insert_file(a.user_id, "pdf", "pdf", "same.pdf", &sha(12))
        .await;
    let file_b = api
        .db
        .insert_file(b.user_id, "pdf", "pdf", "same.pdf", &sha(12))
        .await;
    let first = api.create_import(b, "test", &[file_b]).await;
    assert_eq!(first.status, 202);
    let mine = api.create_import(a, "test", &[file_a]).await;
    assert_eq!(mine.status, 202, "{}", mine.text());
    assert_ne!(mine.json()["id"], first.json()["id"]);
    let theirs = api.create_import(a, "test", &[file_b]).await;
    assert_eq!(theirs.status, 404, "B's file is not found for A");
    assert_eq!(theirs.code(), "NOT_FOUND");
    assert_eq!(
        api.db.count("SELECT count(*) FROM imports").await,
        2,
        "nothing was created by the refused call"
    );
}

#[tokio::test]
async fn f01_r31_delete_import_is_trash_and_repeatable_and_hides_it_from_the_list() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 13).await;
    let keep = book_import(&api, owner, 14).await;
    let delete_it = || api.send(api.as_user(delete(&path(&book.id, "")).fresh_key(), owner));
    assert_eq!(delete_it().await.status, 204);
    assert_eq!(delete_it().await.status, 204);
    assert_eq!(api.get_import(owner, &book.id).await.status, 404);
    let listed = api
        .send(api.as_user(get("/api/v1/imports"), owner))
        .await
        .json();
    let ids: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [keep.id.as_str()]);
    let row: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT deleted_at FROM imports WHERE id = $1")
            .bind(Uuid::parse_str(&book.id).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert!(row.is_some(), "the row is kept with a deleted_at");
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM files WHERE deleted_at IS NULL")
            .await,
        4
    );
    assert_eq!(api.db.count("SELECT count(*) FROM tests").await, 0);
    let unknown = api
        .send(api.as_user(
            delete(&path(&Uuid::now_v7().to_string(), "")).fresh_key(),
            owner,
        ))
        .await;
    assert_eq!(unknown.status, 404);
}

#[tokio::test]
async fn f01_r19_user_b_gets_404_on_every_import_route_of_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let book = book_import(&api, a, 15).await;
    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    api.finish(&book.id, Step::TestsDetected).await;
    let unknown = Uuid::now_v7().to_string();
    let before = api.get_import(a, &book.id).await;
    let events = api.event_count().await;

    type Call = Box<dyn Fn(&str) -> support::Req>;
    let calls: Vec<(&str, Call)> = vec![
        ("get", Box::new(|id| get(&path(id, "")))),
        ("delete", Box::new(|id| delete(&path(id, "")).fresh_key())),
        ("detected", Box::new(|id| get(&path(id, "/detected-tests")))),
        (
            "select",
            Box::new(|id| {
                post(&path(id, "/select-tests"))
                    .fresh_key()
                    .json(&json!({"tests": [1]}))
            }),
        ),
        (
            "audio-map",
            Box::new(|id| {
                put(&path(id, "/audio-map"))
                    .fresh_key()
                    .json(&json!({"items": []}))
            }),
        ),
        (
            "retry",
            Box::new(|id| {
                post(&path(id, "/retry"))
                    .fresh_key()
                    .json(&json!({"step": "checked"}))
            }),
        ),
    ];
    for (name, call) in &calls {
        let theirs = api.send(api.as_user(call(&book.id), b)).await;
        let missing = api.send(api.as_user(call(&unknown), b)).await;
        assert_eq!(theirs.status, 404, "{name}: {}", theirs.text());
        assert_eq!(theirs.without_trace(), missing.without_trace(), "{name}");
    }
    let after = api.get_import(a, &book.id).await;
    assert_eq!(after.json(), before.json());
    assert_eq!(after.header("etag"), before.header("etag"));
    assert_eq!(api.event_count().await, events);

    let steal = api.create_import(b, "book", &[book.pdf]).await;
    assert_eq!(steal.status, 404);
    let links = api
        .post_json(
            b,
            "/api/v1/media/links",
            &json!({"items": [{"type": "audio", "id": book.audio}]}),
        )
        .await;
    assert_eq!(links.status, 404);
    let list_b = api
        .send(api.as_user(get("/api/v1/imports"), b))
        .await
        .json();
    assert_eq!(list_b["items"], json!([]));
}

#[tokio::test]
async fn f01_r03_list_imports_pages_by_cursor_without_gaps_or_repeats() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let mut created = Vec::new();
    for seed in 0..45u8 {
        let file = api
            .db
            .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(seed))
            .await;
        let reply = api.create_import(owner, "test", &[file]).await;
        assert_eq!(reply.status, 202);
        created.push(reply.json()["id"].as_str().unwrap().to_owned());
        api.clock.advance(1);
    }
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let url = match &cursor {
            Some(cursor) => format!("/api/v1/imports?limit=20&cursor={cursor}"),
            None => "/api/v1/imports?limit=20".to_owned(),
        };
        let page = api.send(api.as_user(get(&url), owner)).await;
        assert_eq!(page.status, 200, "{}", page.text());
        let body = page.json();
        pages += 1;
        for item in body["items"].as_array().unwrap() {
            seen.push(item["id"].as_str().unwrap().to_owned());
        }
        if body["has_more"] == true {
            cursor = Some(body["next_cursor"].as_str().unwrap().to_owned());
        } else {
            assert!(body["next_cursor"].is_null());
            break;
        }
    }
    assert_eq!(pages, 3);
    created.reverse();
    assert_eq!(seen, created, "newest first, each exactly once");
    for bad in [
        "limit=0",
        "limit=101",
        "limit=x",
        "cursor=not-a-cursor",
        "cursor=",
    ] {
        let reply = api
            .send(api.as_user(get(&format!("/api/v1/imports?{bad}")), owner))
            .await;
        assert_eq!(reply.status, 400, "{bad}");
    }
    let default = api
        .send(api.as_user(get("/api/v1/imports"), owner))
        .await
        .json();
    assert_eq!(default["items"].as_array().unwrap().len(), 20);
}

#[tokio::test]
async fn f01_r03_events_are_written_with_the_state_change_or_not_at_all() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 16).await;
    api.finish(&book.id, Step::Checked).await;
    let before_events = api.event_count().await;
    let before_state = api.get_import(owner, &book.id).await;

    let (attempt, hash) = api.step_run(&book.id, "paged").await;
    {
        let mut tx = api.db.pool.begin().await.unwrap();
        let recorded = record_step_result_by_worker(
            &mut tx,
            api.import_env(),
            StepReport {
                import_id: Uuid::parse_str(&book.id).unwrap(),
                step: Step::Paged,
                scope: "",
                attempt,
                input_hash: &hash,
                outcome: Outcome::Done {
                    result: json!({"pages": 9}),
                    output_hash: common_hash("paged"),
                    warnings: 0,
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(recorded, Recorded::Applied);
        // An error right after the state change: the transaction is dropped, not committed.
    }
    assert_eq!(api.event_count().await, before_events, "no event is left");
    let after = api.get_import(owner, &book.id).await;
    assert_eq!(after.json(), before_state.json());
    assert_eq!(api.step_status(&book.id, "paged").await, "pending");

    api.finish(&book.id, Step::Paged).await;
    let progressed = api.events("content.import.progressed.v1").await;
    assert_eq!(progressed.len(), 2);
    assert_eq!(progressed[1]["step"], "paged");
    assert_eq!(progressed[1]["status"], "done");
    assert_eq!(progressed[1]["progress"], 25);
    let rows: Vec<(String, Option<Uuid>)> =
        sqlx::query_as("SELECT subject, user_id FROM outbox_events")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert!(!rows.is_empty());
    for (subject, user_id) in rows {
        assert_eq!(user_id, Some(owner.user_id), "{subject}");
    }
    let all = api.events("content.import.requested.v1").await;
    let text = serde_json::to_string(&[all, progressed]).unwrap();
    for forbidden in [
        "book.pdf",
        "audio1.mp3",
        "filename",
        "prompt",
        "answer",
        "transcript",
    ] {
        assert!(!text.contains(forbidden), "events hold {forbidden}");
    }
}

#[tokio::test]
async fn a_worker_that_reports_progress_moves_the_step_to_running() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 17).await;
    let recorded = api
        .report(&book.id, Step::Checked, Outcome::Progress { percent: 40 })
        .await;
    assert_eq!(recorded, Recorded::Applied);
    assert_eq!(api.step_status(&book.id, "checked").await, "running");
    let progressed = api.events("content.import.progressed.v1").await;
    assert_eq!(progressed.last().unwrap()["progress"], 40);
    assert_eq!(progressed.last().unwrap()["status"], "running");
    api.finish(&book.id, Step::Checked).await;
    assert_eq!(api.step_status(&book.id, "checked").await, "done");
}

#[tokio::test]
async fn results_that_break_the_rules_are_refused_and_nothing_is_stored() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 18).await;
    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    let events = api.event_count().await;
    let (attempt, hash) = api.step_run(&book.id, "tests_detected").await;
    let bad_results = [
        json!({"tests": "none"}),
        json!({"tests": [{"n": 0, "printed_page": 1, "skills": [], "audio_matched": true}]}),
        json!({"tests": [{"n": 1, "printed_page": 1, "skills": ["cooking"], "audio_matched": true}]}),
        json!({"tests": [
            {"n": 1, "printed_page": 1, "skills": [], "audio_matched": true},
            {"n": 1, "printed_page": 2, "skills": [], "audio_matched": true},
        ]}),
        json!({"text": "x".repeat(17 * 1024)}),
    ];
    for result in bad_results {
        let mut tx = api.db.pool.begin().await.unwrap();
        let refused = record_step_result_by_worker(
            &mut tx,
            api.import_env(),
            StepReport {
                import_id: Uuid::parse_str(&book.id).unwrap(),
                step: Step::TestsDetected,
                scope: "",
                attempt,
                input_hash: &hash,
                outcome: Outcome::Done {
                    result: result.clone(),
                    output_hash: common_hash("x"),
                    warnings: 0,
                },
            },
        )
        .await;
        assert!(refused.is_err(), "{result}");
    }
    assert_eq!(api.event_count().await, events);
    assert_eq!(api.step_status(&book.id, "tests_detected").await, "pending");
}

#[tokio::test]
async fn create_import_checks_kind_files_and_the_video_address() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(20))
        .await;
    let speaking = api.create_import(owner, "speaking_set", &[pdf]).await;
    assert_eq!(speaking.status, 422);
    assert_eq!(speaking.code(), "NOT_AVAILABLE");
    assert_eq!(speaking.json()["errors"][0]["field"], "kind");
    assert_eq!(speaking.json()["errors"][0]["code"], "NOT_AVAILABLE");

    let infected = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "bad.pdf", &sha(21))
        .await;
    sqlx::query("UPDATE files SET scan_state = 'infected' WHERE id = $1")
        .bind(infected)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let refused = api.create_import(owner, "test", &[infected]).await;
    assert_eq!(refused.status, 422);
    assert_eq!(refused.code(), "NO_USABLE_FILE");

    let unknown = api.create_import(owner, "test", &[Uuid::now_v7()]).await;
    assert_eq!(unknown.status, 404);
    let mixed = api
        .create_import(owner, "test", &[pdf, Uuid::now_v7()])
        .await;
    assert_eq!(mixed.status, 404);
    assert_eq!(api.db.count("SELECT count(*) FROM imports").await, 0);

    let create = |body: Value| {
        let api = &api;
        async move { api.post_json(owner, "/api/v1/imports", &body).await }
    };
    for body in [
        json!({"kind": "test", "file_ids": []}),
        json!({"kind": "test", "file_ids": ["nope"]}),
        json!({"kind": "other", "file_ids": [pdf]}),
        json!({"kind": "test", "file_ids": [pdf, pdf]}),
        json!({"kind": "test", "file_ids": [pdf], "youtube_url": "https://evil.example/watch?v=dQw4w9WgXcQ"}),
        json!({"kind": "test", "file_ids": [pdf], "youtube_url": "http://youtu.be/dQw4w9WgXcQ"}),
        json!({"kind": "test", "file_ids": [pdf], "owner_id": Uuid::now_v7()}),
    ] {
        let reply = create(body.clone()).await;
        assert_eq!(reply.status, 422, "{body}: {}", reply.text());
    }
    let bad_video = create(json!({
        "kind": "test", "file_ids": [pdf], "youtube_url": "https://example.com/x"
    }))
    .await;
    assert_eq!(bad_video.json()["errors"][0]["field"], "youtube_url");
    assert_eq!(bad_video.json()["errors"][0]["code"], "INVALID");

    let with_video = create(json!({
        "kind": "test", "file_ids": [pdf], "youtube_url": "https://youtu.be/dQw4w9WgXcQ?si=abc"
    }))
    .await;
    assert_eq!(with_video.status, 202, "{}", with_video.text());
    let stored: Option<String> = sqlx::query_scalar("SELECT youtube_video_id FROM imports")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(stored.as_deref(), Some("dQw4w9WgXcQ"));
    let without_video = create(json!({"kind": "test", "file_ids": [pdf]})).await;
    assert_eq!(
        without_video.status, 202,
        "the video is part of what was imported"
    );

    let many: Vec<Uuid> = (0..51).map(|_| Uuid::now_v7()).collect();
    assert_eq!(
        create(json!({"kind": "book", "file_ids": many}))
            .await
            .status,
        422
    );
}

#[tokio::test]
async fn a_test_import_skips_the_book_steps_and_finishes_the_preview_itself() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "t.pdf", &sha(22))
        .await;
    let reply = api.create_import(owner, "test", &[pdf]).await;
    let id = reply.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(step_status(&reply.json(), "tests_detected"), "skipped");
    assert_eq!(step_status(&reply.json(), "tests_selected"), "skipped");
    api.finish(&id, Step::Checked).await;
    api.finish(&id, Step::Paged).await;
    assert_eq!(
        api.requested("recognized").await.len(),
        1,
        "no choice of tests"
    );
    api.finish(&id, Step::Recognized).await;
    api.finish(&id, Step::Transcribed).await;
    api.finish(&id, Step::Aligned).await;
    let state = api.get_import(owner, &id).await.json();
    assert_eq!(state["state"], "preview");
    assert_eq!(step_status(&state, "preview"), "done");
    assert!(
        api.requested("preview").await.is_empty(),
        "content finishes it itself"
    );
    let steps = state["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 8);
}

#[tokio::test]
async fn the_state_shows_the_draft_listening_section_of_the_import() {
    use content::domain::tree::{SectionContent, Skill};
    use content::store::tree::{NewTest, create_test, save_section_draft};

    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "t.pdf", &sha(23))
        .await;
    let id = api.create_import(owner, "test", &[pdf]).await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut tx = api.db.pool.begin().await.unwrap();
    let ctx = api.db.ctx();
    let test_id = create_test(
        &mut tx,
        ctx,
        owner.user_id,
        &NewTest {
            title: "Draft",
            source_kind: "user_upload",
            test_set_id: None,
            number: None,
        },
    )
    .await
    .unwrap();
    let mut content = SectionContent::default();
    content.groups.push(content::domain::tree::Group {
        part: 1,
        position: 1,
        kind: "form_completion".to_owned(),
        instruction: String::new(),
        shared_text: None,
        options: None,
        first_question: 1,
        last_question: 3,
        questions: (1..=3)
            .map(|n| content::domain::tree::Question {
                lineage_id: Uuid::now_v7(),
                number: n,
                part: 1,
                question_type: "form_completion".to_owned(),
                prompt: format!("Q{n}"),
                body: json!({}),
                word_limit: None,
                flags: if n == 2 {
                    vec!["NEEDS_CHECK_OCR".to_owned()]
                } else {
                    Vec::new()
                },
                answers: Vec::new(),
                evidence: None,
            })
            .collect(),
    });
    save_section_draft(
        &mut tx,
        ctx,
        owner.user_id,
        test_id,
        Skill::Listening,
        Some(Uuid::parse_str(&id).unwrap()),
        &content,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let state = api.get_import(owner, &id).await.json();
    assert_eq!(
        state["sections"],
        json!({"listening": {"questions": 3, "needs_check": 1}})
    );
}

#[tokio::test]
async fn f01_r09_file_used_by_an_import_cannot_be_deleted_until_the_import_is_dropped() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (done, upload_id) = api
        .upload_all(
            owner,
            "used.mp3",
            &[bytes_with_head(MP3_HEAD, 3000)],
            &sha(24),
        )
        .await;
    assert_eq!(done.status, 200);
    let file_id = Uuid::parse_str(done.json()["file_id"].as_str().unwrap()).unwrap();
    let reply = api.create_import(owner, "test", &[file_id]).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    let blocked = api.cancel(owner, &upload_id).await;
    assert_eq!(blocked.status, 409, "{}", blocked.text());
    assert_eq!(blocked.code(), "IN_USE");
    let removed = api
        .send(api.as_user(
            delete(&path(reply.json()["id"].as_str().unwrap(), "")).fresh_key(),
            owner,
        ))
        .await;
    assert_eq!(removed.status, 204);
    assert_eq!(api.cancel(owner, &upload_id).await.status, 204);
}

#[tokio::test]
async fn f01_r09_a_file_is_not_deleted_while_an_import_of_it_is_being_made() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let (done, upload_id) = api
        .upload_all(
            owner,
            "racing.mp3",
            &[bytes_with_head(MP3_HEAD, 3000)],
            &sha(42),
        )
        .await;
    assert_eq!(done.status, 200);
    let file_id = Uuid::parse_str(done.json()["file_id"].as_str().unwrap()).unwrap();
    let mut tx = api.db.pool.begin().await.unwrap();
    create_import(
        &mut tx,
        api.import_env(),
        owner.user_id,
        &NewImport {
            kind: ImportKind::Test,
            file_ids: vec![file_id],
            youtube_url: None,
        },
    )
    .await
    .unwrap();
    let (blocked, ()) = tokio::join!(api.cancel(owner, &upload_id), async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        tx.commit().await.unwrap();
    });
    assert_eq!(blocked.status, 409, "{}", blocked.text());
    assert_eq!(blocked.code(), "IN_USE");
    let kept: bool = sqlx::query_scalar("SELECT deleted_at IS NULL FROM files WHERE id = $1")
        .bind(file_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert!(kept, "the file stays");
}

#[tokio::test]
async fn f01_r01_create_media_links_page_and_audio_are_all_or_nothing() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let book = book_import(&api, a, 25).await;
    let other = book_import(&api, b, 26).await;
    let page = |import: &str, number: i32, owner: Uuid, file: Uuid| {
        let import = Uuid::parse_str(import).unwrap();
        let pool = api.db.pool.clone();
        let now = api.now();
        async move {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO import_pages (id, import_id, file_id, pdf_page, storage_key, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(id)
            .bind(import)
            .bind(file)
            .bind(number)
            .bind(format!("pages/{owner}/{id}.png"))
            .bind(now)
            .execute(&pool)
            .await
            .unwrap();
            id
        }
    };
    let mine = page(&book.id, 1, a.user_id, book.pdf).await;
    let theirs = page(&other.id, 1, b.user_id, other.pdf).await;
    let links = |items: Value| {
        let api = &api;
        async move {
            api.post_json(a, "/api/v1/media/links", &json!({"items": items}))
                .await
        }
    };

    let refused = links(json!([
        {"type": "audio", "id": book.audio},
        {"type": "page", "id": mine},
        {"type": "page", "id": theirs},
    ]))
    .await;
    assert_eq!(refused.status, 404, "{}", refused.text());
    assert!(!refused.text().contains("\"url\""), "no link comes back");

    let ok = links(json!([
        {"type": "page", "id": mine},
        {"type": "audio", "id": book.audio},
    ]))
    .await;
    assert_eq!(ok.status, 200, "{}", ok.text());
    let items = ok.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 2);
    assert!(
        items[0]["url"]
            .as_str()
            .unwrap()
            .contains(&format!("pages/{}", a.user_id))
    );
    assert!(
        items[1]["url"]
            .as_str()
            .unwrap()
            .contains(&book.audio.to_string())
            || {
                items[1]["url"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("uploads/{}", a.user_id))
            }
    );
    let expires = |item: &Value| {
        time::OffsetDateTime::parse(
            item["expires_at"].as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap()
    };
    let page_ttl = (expires(&items[0]) - api.now()).whole_seconds();
    let audio_ttl = (expires(&items[1]) - api.now()).whole_seconds();
    assert!((595..=605).contains(&page_ttl), "{page_ttl}");
    assert!((14_395..=14_405).contains(&audio_ttl), "{audio_ttl}");

    let pdf_as_audio = links(json!([{"type": "audio", "id": book.pdf}])).await;
    assert_eq!(pdf_as_audio.status, 404);
    let bad = links(json!([{"type": "video", "id": book.pdf}])).await;
    assert_eq!(bad.status, 422);
    let empty = links(json!([])).await;
    assert_eq!(empty.status, 422);
}

#[tokio::test]
async fn f01_r09_missing_idempotency_key_is_400_on_every_write_and_a_replay_writes_one_row() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(27))
        .await;
    let any = Uuid::now_v7().to_string();
    let writes = vec![
        post("/api/v1/imports").json(&json!({"kind": "test", "file_ids": [pdf]})),
        post(&path(&any, "/select-tests")).json(&json!({"tests": [1]})),
        post(&path(&any, "/retry")).json(&json!({"step": "checked"})),
        put(&path(&any, "/audio-map")).json(&json!({"items": []})),
        delete(&path(&any, "")),
    ];
    for request in writes {
        let reply = api.send(api.as_user(request, owner)).await;
        assert_eq!(reply.status, 400, "{}", reply.text());
        assert_eq!(reply.code(), "IDEMPOTENCY_KEY_REQUIRED");
    }
    assert_eq!(api.db.count("SELECT count(*) FROM imports").await, 0);

    let key = Uuid::now_v7();
    let send = || {
        api.send(
            api.as_user(
                post("/api/v1/imports")
                    .key(key)
                    .json(&json!({"kind": "test", "file_ids": [pdf]})),
                owner,
            ),
        )
    };
    let first = send().await;
    let second = send().await;
    assert_eq!(first.status, 202);
    assert_eq!(second.status, 202);
    assert_eq!(first.json(), second.json());
    assert_eq!(
        second.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(api.db.count("SELECT count(*) FROM imports").await, 1);
    assert_eq!(api.requested("checked").await.len(), 1);
    let other_body = api
        .send(
            api.as_user(
                post("/api/v1/imports")
                    .key(key)
                    .json(&json!({"kind": "book", "file_ids": [pdf]})),
                owner,
            ),
        )
        .await;
    assert_eq!(other_body.status, 409);
    assert_eq!(other_body.code(), "IDEMPOTENCY_MISMATCH");
}

#[tokio::test]
async fn the_import_routes_not_built_yet_are_a_plain_404() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_import(&api, owner, 28).await;
    for (method_get, route) in [
        (true, path(&book.id, "/pages/1")),
        (true, path(&book.id, "/sections/listening")),
        (false, path(&book.id, "/sections/listening/undo")),
        (false, path(&book.id, "/complete")),
    ] {
        let request = if method_get {
            get(&route)
        } else {
            post(&route).fresh_key().json(&json!({}))
        };
        let reply = api.send(api.as_user(request, owner)).await;
        assert_eq!(reply.status, 404, "{route}");
        assert_eq!(
            reply.header("content-type").as_deref(),
            Some("application/problem+json")
        );
    }
}
