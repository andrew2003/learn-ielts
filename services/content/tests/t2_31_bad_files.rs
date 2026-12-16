//! A bad file of an import is named and replaced one at a time (F01-R09): which file, which page or
//! part and how to fix it; only the steps that read the new file run again; a file that is bad a
//! second time is left out and the good parts stay in the draft.
#![cfg(test)]

use crate::support;

use content::domain::flow::Step;
use content::store::imports::{FileProblem, Outcome, Recorded};
use serde_json::{Value, json};
use support::flow::{Flow, Rules, Spec, path};
use support::{Caller, sha};
use uuid::Uuid;

fn problems(state: &Value) -> Vec<Value> {
    state["problems"].as_array().cloned().unwrap_or_default()
}

fn jobs(flow: &Flow, kind: &str) -> usize {
    flow.jobs_of(kind).len()
}

async fn two_pdfs(rules: Rules) -> Flow {
    let flow = Flow::start(Spec {
        extra_pdfs: 1,
        rules,
        ..Spec::default()
    })
    .await;
    flow.confirm_audio().await;
    flow
}

/// The second PDF (slot 2) is corrupt.
async fn corrupt_second_pdf() -> Flow {
    let flow = two_pdfs(Rules::default()).await;
    let second = flow.pdfs[1];
    flow.set_rules(|rules| {
        rules
            .split_fails
            .insert(second, ("FILE_CORRUPT", false, Some(3)));
    });
    flow.pump().await;
    flow
}

#[tokio::test]
async fn f01_r09_error_names_file_page_and_fix() {
    let flow = corrupt_second_pdf().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "failed", "{state}");
    assert_eq!(flow.step("paged").await["status"], "failed");
    let found = problems(&state);
    assert_eq!(found.len(), 1, "only the bad file is named: {state}");
    assert_eq!(
        found[0],
        json!({"slot": 2, "file_id": flow.pdfs[1], "step": "paged", "code": "FILE_CORRUPT",
            "page": 3, "fix": "UPLOAD_AGAIN", "status": "open", "attempts": 1})
    );
    let text = state.to_string();
    assert!(
        !text.contains(".pdf") && !text.contains("My Practice"),
        "no file name: {text}"
    );

    let infected = Flow::start(Spec::default()).await;
    let pdf = infected.pdfs[0];
    infected.set_rules(|rules| {
        rules
            .split_fails
            .insert(pdf, ("FILE_INFECTED", false, None));
    });
    infected.confirm_audio().await;
    infected.pump().await;
    let found = problems(&infected.state().await);
    assert_eq!(found[0]["fix"], "SCAN_CLEAN_COPY");
    assert_eq!(found[0]["code"], "FILE_INFECTED");
    assert!(found[0].get("page").is_none());

    let photo = Flow::start(Spec::default()).await;
    let pdf = photo.pdfs[0];
    photo.set_rules(|rules| {
        rules
            .split_fails
            .insert(pdf, ("IMAGE_UNREADABLE", false, None));
    });
    photo.confirm_audio().await;
    photo.pump().await;
    assert_eq!(problems(&photo.state().await)[0]["fix"], "RETAKE_PHOTO");

    let later = Flow::start(Spec::default()).await;
    let pdf = later.pdfs[0];
    later.set_rules(|rules| {
        rules
            .split_fails
            .insert(pdf, ("SANDBOX_UNAVAILABLE", true, None));
    });
    later.confirm_audio().await;
    later.pump().await;
    let state = later.state().await;
    assert!(
        problems(&state).is_empty(),
        "a fault that goes away names no file: {state}"
    );
    let paged = later.step("paged").await;
    assert_eq!(
        (paged["status"].clone(), paged["retryable"].clone()),
        (json!("failed"), json!(true))
    );
}

#[tokio::test]
async fn f01_r09_a_failed_audio_part_is_named_without_failing_the_step() {
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    let second = flow.audio[1];
    flow.set_rules(|rules| {
        rules.stt_fails.insert(second, ("STT_FAILED", false));
    });
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert_eq!(flow.step("transcribed").await["status"], "done");
    let found = problems(&state);
    assert_eq!(found.len(), 1, "{state}");
    assert_eq!(found[0]["step"], "transcribed");
    assert_eq!(found[0]["part"], 2);
    assert_eq!(
        found[0]["slot"], 3,
        "one PDF, then the audio files in order"
    );
    assert_eq!(found[0]["fix"], "UPLOAD_AUDIO_AGAIN");
    assert_eq!(found[0]["status"], "open");
}

#[tokio::test]
async fn f01_r09_replacing_reruns_only_what_reads_that_file() {
    // An audio file: speech-to-text again, never the pages.
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    let second = flow.audio[1];
    flow.set_rules(|rules| {
        rules.stt_fails.insert(second, ("STT_FAILED", false));
    });
    flow.pump().await;
    let (splits, ocrs, stts) = (
        jobs(&flow, "import.page_split"),
        jobs(&flow, "import.ocr"),
        jobs(&flow, "stt.words"),
    );
    let fresh = flow.new_file("audio", "mp3", 90).await;
    let reply = flow.replace(3, fresh).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    flow.pump().await;
    assert_eq!(
        jobs(&flow, "import.page_split"),
        splits,
        "pages do not run again"
    );
    assert_eq!(jobs(&flow, "import.ocr"), ocrs, "pages are not read again");
    assert!(jobs(&flow, "stt.words") > stts, "the speech runs again");
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert!(problems(&state).is_empty(), "{state}");
    let part_two = flow.step("transcribed").await["parts"][1].clone();
    assert_eq!(part_two["status"], "done");

    // A PDF: the pages again, never the speech.
    let flow = corrupt_second_pdf().await;
    let splits = jobs(&flow, "import.page_split");
    assert_eq!(jobs(&flow, "stt.words"), 0, "the flow stopped at the pages");
    let second = flow.pdfs[1];
    flow.set_rules(|rules| {
        rules.split_fails.remove(&second);
    });
    let fresh = flow.new_file("pdf", "pdf", 91).await;
    let reply = flow.replace(2, fresh).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    flow.pump().await;
    assert!(jobs(&flow, "import.page_split") > splits);
    assert_eq!(
        jobs(&flow, "stt.words"),
        4,
        "the speech runs once, for the four parts"
    );
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert!(problems(&state).is_empty());
}

#[tokio::test]
async fn f01_r09_same_bytes_or_wrong_kind_is_refused() {
    let flow = corrupt_second_pdf().await;
    let same = flow
        .api
        .db
        .insert_file(flow.owner.user_id, "pdf", "pdf", "again.pdf", &sha(31))
        .await;
    let reply = flow.replace(2, same).await;
    assert_eq!(reply.status, 422, "{}", reply.text());
    assert_eq!(reply.code(), "REJECTED_AGAIN");
    let audio = flow.new_file("audio", "mp3", 92).await;
    let wrong = flow.replace(2, audio).await;
    assert_eq!(wrong.status, 422, "{}", wrong.text());
    assert_eq!(wrong.json()["errors"][0]["field"], "file_id");
    assert_eq!(wrong.json()["errors"][0]["code"], "WRONG_KIND");
    let good = flow.new_file("pdf", "pdf", 93).await;
    let no_problem = flow.replace(1, good).await;
    assert_eq!(no_problem.status, 409, "{}", no_problem.text());
    assert_eq!(no_problem.code(), "NO_PROBLEM");
    let infected = flow.new_file("pdf", "pdf", 94).await;
    sqlx::query("UPDATE files SET scan_state = 'infected' WHERE id = $1")
        .bind(infected)
        .execute(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(flow.replace(2, infected).await.code(), "REJECTED_AGAIN");

    let stranger = Caller::new();
    let theirs = flow
        .api
        .db
        .insert_file(stranger.user_id, "pdf", "pdf", "x.pdf", &sha(95))
        .await;
    let foreign_file = flow.replace(2, theirs).await;
    assert_eq!(foreign_file.status, 404);
    let foreign_caller = flow.replace_as(stranger, 2, good, Uuid::now_v7()).await;
    let unknown_slot = flow.replace(99, good).await;
    assert_eq!(foreign_caller.status, 404);
    assert_eq!(unknown_slot.status, 404);
    assert_eq!(foreign_caller.without_trace(), unknown_slot.without_trace());
    let state = flow.state().await;
    assert_eq!(
        problems(&state)[0]["attempts"],
        1,
        "nothing changed: {state}"
    );

    let twin = flow
        .api
        .create_import(
            flow.owner,
            "test",
            &[
                flow.pdfs[0],
                good,
                flow.audio[0],
                flow.audio[1],
                flow.audio[2],
                flow.audio[3],
            ],
        )
        .await;
    assert_eq!(twin.status, 202, "{}", twin.text());
    let duplicate = flow.replace(2, good).await;
    assert_eq!(duplicate.status, 409, "{}", duplicate.text());
    assert_eq!(duplicate.code(), "DUPLICATE_IMPORT");
    assert_eq!(duplicate.json()["existing_import_id"], twin.json()["id"]);
}

#[tokio::test]
async fn f01_r09_second_failure_rejects_and_keeps_the_good_part() {
    let flow = corrupt_second_pdf().await;
    let again = flow.new_file("pdf", "pdf", 96).await;
    flow.set_rules(|rules| {
        rules
            .split_fails
            .insert(again, ("FILE_CORRUPT", false, None));
    });
    let reply = flow.replace(2, again).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(
        state["state"], "preview",
        "the import goes on without the file: {state}"
    );
    assert_eq!(state["sections"]["listening"]["questions"], 40);
    let found = problems(&state);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0]["status"].clone(), found[0]["attempts"].clone()),
        (json!("rejected"), json!(2))
    );

    let refused = flow.replace(2, flow.new_file("pdf", "pdf", 97).await).await;
    assert_eq!(refused.status, 422, "{}", refused.text());
    assert_eq!(refused.code(), "REJECTED_AGAIN");

    let preview = flow
        .api
        .send(flow.api.as_user(
            support::get(&path(&flow.import, "/sections/listening")),
            flow.owner,
        ))
        .await;
    let codes: Vec<String> = preview.json()["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap().to_owned())
        .collect();
    assert!(codes.contains(&"FILE_REJECTED".to_owned()), "{codes:?}");
    let blocked = flow.complete(false).await;
    assert_eq!(blocked.status, 422, "{}", blocked.text());
    assert_eq!(blocked.code(), "WARNINGS_NOT_CONFIRMED");
    let done = flow.complete(true).await;
    assert_eq!(done.status, 200, "{}", done.text());
}

#[tokio::test]
async fn f01_r09_a_rejected_audio_part_stays_a_failed_part() {
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    let second = flow.audio[1];
    flow.set_rules(|rules| {
        rules.stt_fails.insert(second, ("STT_FAILED", false));
    });
    flow.pump().await;
    let again = flow.new_file("audio", "mp3", 98).await;
    flow.set_rules(|rules| {
        rules.stt_fails.insert(again, ("STT_FAILED", false));
    });
    assert_eq!(flow.replace(3, again).await.status, 200);
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert_eq!(problems(&state)[0]["status"], "rejected");
    let parts = flow.step("aligned").await["parts"].clone();
    let statuses: Vec<(i64, String)> = parts
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["part"].as_i64().unwrap(),
                p["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        statuses,
        [
            (1, "done".into()),
            (2, "failed".into()),
            (3, "done".into()),
            (4, "done".into())
        ]
    );
    assert_eq!(state["sections"]["listening"]["questions"], 40);
}

#[tokio::test]
async fn f01_r09_a_speech_to_text_outage_never_blames_the_file() {
    // A retryable fault of the provider on the first file: the part fails, no file is named.
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    let second = flow.audio[1];
    flow.set_rules(|rules| {
        rules.stt_fails.insert(second, ("STT_TIMEOUT", true));
    });
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert!(problems(&state).is_empty(), "{state}");
    let parts = flow.step("transcribed").await["parts"].clone();
    assert_eq!(parts[1]["status"], "failed", "{parts}");

    // A real bad file, then the replacement meets an outage: the slot is not rejected.
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    let second = flow.audio[1];
    flow.set_rules(|rules| {
        rules.stt_fails.insert(second, ("STT_FAILED", false));
    });
    flow.pump().await;
    assert_eq!(problems(&flow.state().await)[0]["status"], "open");
    let again = flow.new_file("audio", "mp3", 97).await;
    flow.set_rules(|rules| {
        rules
            .stt_fails
            .insert(again, ("PROVIDER_UNAVAILABLE", false));
    });
    assert_eq!(flow.replace(3, again).await.status, 200);
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert!(
        problems(&state).iter().all(|p| p["status"] != "rejected"),
        "{state}"
    );
    assert!(problems(&state).is_empty(), "{state}");
    let preview = flow
        .api
        .send(flow.api.as_user(
            support::get(&path(&flow.import, "/sections/listening")),
            flow.owner,
        ))
        .await;
    let codes: Vec<String> = preview.json()["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap().to_owned())
        .collect();
    assert!(!codes.contains(&"FILE_REJECTED".to_owned()), "{codes:?}");
}

#[tokio::test]
async fn f01_r09_nothing_usable_is_rejected() {
    let flow = Flow::start(Spec::default()).await;
    flow.confirm_audio().await;
    let pdf = flow.pdfs[0];
    flow.set_rules(|rules| {
        rules.split_fails.insert(pdf, ("FILE_CORRUPT", false, None));
    });
    flow.pump().await;
    let again = flow.new_file("pdf", "pdf", 99).await;
    flow.set_rules(|rules| {
        rules
            .split_fails
            .insert(again, ("FILE_CORRUPT", false, None));
    });
    assert_eq!(flow.replace(1, again).await.status, 200);
    flow.pump().await;
    let state = flow.state().await;
    assert_eq!(state["state"], "rejected", "{state}");
    let paged = flow.step("paged").await;
    assert_eq!(
        (
            paged["status"].clone(),
            paged["code"].clone(),
            paged["retryable"].clone()
        ),
        (json!("failed"), json!("NO_USABLE_FILE"), json!(false))
    );
    let untouched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM import_files f JOIN files x ON x.id = f.file_id \
         WHERE x.kind = 'audio' AND f.rejected_at IS NULL AND f.problem_code IS NULL",
    )
    .fetch_one(&flow.api.db.pool)
    .await
    .unwrap();
    assert_eq!(untouched, 4, "the audio files are not touched");
}

#[tokio::test]
async fn f01_r09_late_result_of_the_old_file_is_ignored() {
    let flow = corrupt_second_pdf().await;
    let import = Uuid::parse_str(&flow.import).unwrap();
    let (attempt, hash) = flow.api.step_run(&flow.import, "paged").await;
    let fresh = flow.new_file("pdf", "pdf", 100).await;
    flow.set_rules(|rules| {
        rules.split_fails.clear();
    });
    assert_eq!(flow.replace(2, fresh).await.status, 200);
    let events = flow.api.event_count().await;
    let mut tx = flow.api.db.pool.begin().await.unwrap();
    let recorded = content::store::imports::record_step_result_by_worker(
        &mut tx,
        flow.api.import_env(),
        content::store::imports::StepReport {
            import_id: import,
            step: Step::Paged,
            scope: "",
            attempt,
            input_hash: &hash,
            outcome: Outcome::Failed {
                code: "FILE_CORRUPT".to_owned(),
                retryable: false,
            },
            problems: &[FileProblem {
                file_id: fresh,
                code: "FILE_CORRUPT".to_owned(),
                part: None,
                page: Some(1),
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(recorded, Recorded::Ignored);
    assert_eq!(flow.api.event_count().await, events, "no event");
    let problem: Option<String> =
        sqlx::query_scalar("SELECT problem_code FROM import_files WHERE file_id = $1")
            .bind(fresh)
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(problem, None, "nothing written on the new file");
}

#[tokio::test]
async fn f01_r09_replace_is_safe_to_repeat() {
    let flow = corrupt_second_pdf().await;
    let fresh = flow.new_file("pdf", "pdf", 101).await;
    let key = Uuid::now_v7();
    let first = flow.replace_as(flow.owner, 2, fresh, key).await;
    let second = flow.replace_as(flow.owner, 2, fresh, key).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(second.status, 200);
    assert_eq!(first.text(), second.text(), "the same key, the same answer");
    let attempts: i32 = sqlx::query_scalar("SELECT attempts FROM import_files WHERE slot = 2")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(attempts, 2, "one step");

    let flow = corrupt_second_pdf().await;
    let a = flow.new_file("pdf", "pdf", 102).await;
    let b = flow.new_file("pdf", "pdf", 103).await;
    let (one, two) = tokio::join!(
        flow.replace_as(flow.owner, 2, a, Uuid::now_v7()),
        flow.replace_as(flow.owner, 2, b, Uuid::now_v7())
    );
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{} / {}", one.text(), two.text());
    let loser = if one.status == 409 { &one } else { &two };
    assert_eq!(loser.code(), "NO_PROBLEM");
    let attempts: i32 = sqlx::query_scalar("SELECT attempts FROM import_files WHERE slot = 2")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(attempts, 2, "no double step");
}
