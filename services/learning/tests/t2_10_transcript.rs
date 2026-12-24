//! The transcript route of learning, with the exam lock.

#![cfg(test)]

use crate::support;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use learning::content::{
    AudioLink, ContentError, SectionTranscript, TranscriptSentence, TranscriptWord,
};
use learning::lock::ExamLock;
use learning::practice::PracticeError;
use learning::practice::fake::FakePractice;
use serde_json::{Value, json};
use support::{Api, ManualClock};
use uuid::Uuid;

fn path(section_id: Uuid) -> String {
    format!("/api/v1/listening/sections/{section_id}/transcript")
}

fn transcript(section_id: Uuid) -> SectionTranscript {
    SectionTranscript {
        section_id,
        audio: vec![AudioLink {
            part: 1,
            url: "https://media.example.test/a.mp3?sig=x".to_owned(),
            expires_at: "2026-12-14T09:30:00Z".to_owned(),
            duration_ms: 480_000,
        }],
        sentences: vec![TranscriptSentence {
            id: Uuid::now_v7(),
            part: 1,
            index: 0,
            text: "The library opens at nine.".to_owned(),
            speaker: None,
            start_ms: 12_400,
            end_ms: 15_100,
            question_numbers: vec![3],
            words: vec![TranscriptWord {
                text: "The".to_owned(),
                start_ms: 12_400,
                end_ms: 12_550,
                low_confidence: false,
            }],
        }],
    }
}

fn lock_with(practice: &Arc<FakePractice>) -> (Arc<ManualClock>, ExamLock) {
    let clock = Arc::new(ManualClock::new());
    let lock = ExamLock::new(clock.clone(), practice.clone());
    (clock, lock)
}

#[tokio::test]
async fn f02_r18_lock_asks_practice_once_in_five_seconds() {
    let practice = Arc::new(FakePractice::new());
    let (clock, lock) = lock_with(&practice);
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    practice.open_exam(&[section]);
    assert!(lock.locked(user, section).await);
    clock.advance(3);
    assert!(lock.locked(user, section).await);
    assert_eq!(practice.calls(), 1);
    clock.advance(3);
    assert!(lock.locked(user, section).await);
    assert_eq!(practice.calls(), 2);
    assert!(
        !lock.locked(user, Uuid::now_v7()).await,
        "another section is open"
    );

    lock.forget(user);
    assert!(lock.locked(user, section).await);
    assert_eq!(practice.calls(), 3);
    assert_eq!(practice.asked(), vec![user; 3]);

    let other = Uuid::now_v7();
    assert!(lock.locked(other, section).await);
    assert_eq!(practice.calls(), 4, "each user is asked for on their own");
}

#[tokio::test]
async fn f02_r18_lock_uses_the_last_answer_when_practice_is_down() {
    let practice = Arc::new(FakePractice::new());
    let (clock, lock) = lock_with(&practice);
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();

    // Never known and failing: open.
    practice.answer(Err(PracticeError::Unavailable));
    assert!(!lock.locked(user, section).await);

    practice.open_exam(&[section]);
    assert!(lock.locked(user, section).await);
    practice.answer(Err(PracticeError::Unavailable));
    clock.advance(60);
    assert!(lock.locked(user, section).await, "60 s old: still locked");
    clock.advance(70);
    assert!(!lock.locked(user, section).await, "130 s old: open");
}

#[tokio::test]
async fn f02_r18_the_lock_keeps_at_most_ten_thousand_users() {
    let practice = Arc::new(FakePractice::new());
    let (_clock, lock) = lock_with(&practice);
    let section = Uuid::now_v7();
    practice.open_exam(&[section]);
    for _ in 0..learning::lock::MAX_USERS + 5 {
        lock.locked(Uuid::now_v7(), section).await;
    }
    assert_eq!(lock.remembered(), learning::lock::MAX_USERS);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_transcript_is_locked_while_the_exam_is_open() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    let other_section = Uuid::now_v7();
    api.content.answer(Ok(transcript(section)));
    api.practice.open_exam(&[section]);

    let locked = api.get_as(user, &path(section)).await;
    assert_eq!(locked.status, 409, "{}", locked.text());
    assert_eq!(locked.code(), "EXAM_IN_PROGRESS");
    assert!(api.content.asked().is_empty(), "content is never asked");

    api.content.answer(Ok(transcript(other_section)));
    let free = api.get_as(user, &path(other_section)).await;
    assert_eq!(free.status, 200, "{}", free.text());

    api.practice.answer(Ok(Default::default()));
    api.lock.forget(user);
    api.content.answer(Ok(transcript(section)));
    let after = api.get_as(user, &path(section)).await;
    assert_eq!(after.status, 200, "{}", after.text());
    assert_eq!(api.content.asked().len(), 2);
    assert_eq!(api.content.asked()[1], (user, section, true));
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r05_no_transcript_answers_404_no_transcript() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    api.practice.answer(Ok(Default::default()));

    api.content.answer(Err(ContentError::NoTranscript));
    let none = api.get_as(user, &path(section)).await;
    assert_eq!((none.status, none.code().as_str()), (404, "NO_TRANSCRIPT"));

    api.content.answer(Err(ContentError::NotFound));
    let missing = api.get_as(user, &path(section)).await;
    assert_eq!(
        (missing.status, missing.code().as_str()),
        (404, "NOT_FOUND")
    );

    api.content.answer(Err(ContentError::Unavailable));
    let down = api.get_as(user, &path(section)).await;
    assert_eq!(down.status, 503);
    assert_eq!(down.header("retry-after").as_deref(), Some("5"));

    let bad = api
        .get_as(user, "/api/v1/listening/sections/not-a-uuid/transcript")
        .await;
    assert_eq!(bad.status, 404);
    let unsigned = api
        .send(
            axum::http::Request::get(path(section))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(unsigned.status, 401);
}

fn schema_block(yaml: &str, name: &str) -> String {
    let header = format!("    {name}:\n");
    let start = yaml
        .find(&header)
        .unwrap_or_else(|| panic!("no schema {name}"));
    let rest = &yaml[start + header.len()..];
    let end = rest
        .lines()
        .position(|line| line.starts_with("    ") && !line.starts_with("     "))
        .map_or(rest.len(), |lines| {
            rest.lines().take(lines).map(|l| l.len() + 1).sum()
        });
    rest[..end].to_owned()
}

fn contract_text() -> String {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api/openapi/learning.yaml");
    std::fs::read_to_string(file).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_transcript_response_matches_the_contract() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    api.practice.answer(Ok(Default::default()));
    api.content.answer(Ok(transcript(section)));
    let reply = api.get_as(user, &path(section)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        reply.header("cache-control").as_deref(),
        Some("private, no-store")
    );
    let body = reply.json();
    let yaml = contract_text();
    let keys = |value: &Value| -> BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    for (value, schema) in [
        (&body, "SectionTranscript"),
        (&body["audio"][0], "SectionTranscript"),
        (&body["sentences"][0], "TranscriptSentence"),
        (&body["sentences"][0]["words"][0], "TranscriptWord"),
    ] {
        let block = schema_block(&yaml, schema);
        for key in keys(value) {
            assert!(
                block.contains(&format!("        {key}:"))
                    || block.contains(&format!("              {key}:")),
                "{schema} has no property {key}"
            );
        }
    }
    assert_eq!(body["sentences"][0]["speaker"], Value::Null);
    assert!(body["sentences"][0].get("translation").is_none());
    assert_eq!(body["audio"][0]["part"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_unknown_content_fields_are_not_forwarded() {
    let section = Uuid::now_v7();
    let mut raw = serde_json::to_value(transcript(section)).unwrap();
    raw["version_id"] = json!(Uuid::now_v7());
    raw["sentences"][0]["secret"] = json!("SECRET");
    raw["audio"][0]["storage_key"] = json!("uploads/x");
    let read: SectionTranscript = serde_json::from_value(raw).unwrap();
    let text = serde_json::to_string(&read).unwrap();
    assert!(
        !text.contains("SECRET") && !text.contains("storage_key") && !text.contains("version_id")
    );
}

fn contract_paths() -> BTreeSet<String> {
    let text = contract_text();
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

/// Paths of the contract that have no route yet, each with the task that will serve it.
const SLICE_5_NOT_SERVED: [(&str, &str); 22] = [
    ("/api/v1/progress/overview", "T-5-13"),
    ("/api/v1/progress/skills/{skill}", "T-5-13"),
    ("/api/v1/progress/grammar", "T-5-13"),
    ("/api/v1/reports", "T-5-16"),
    ("/api/v1/reports/{report_id}", "T-5-16"),
    ("/api/v1/progress/export", "T-5-17"),
    ("/api/v1/errors/export", "T-5-17"),
    ("/api/v1/streak", "T-5-03"),
    ("/api/v1/rewards", "T-5-05"),
    ("/api/v1/rewards/challenge", "T-5-05"),
    ("/api/v1/admin/learning/streak-compensation", "T-5-04"),
    ("/api/v1/notifications", "T-5-07"),
    ("/api/v1/notifications/read", "T-5-07"),
    ("/api/v1/notifications/{notification_id}/snooze", "T-5-06"),
    ("/api/v1/notifications/settings", "T-5-07"),
    ("/api/v1/notifications/push-subscriptions", "T-5-07"),
    ("/api/v1/notifications/channel-order", "T-5-07"),
    ("/api/v1/notifications/test", "T-5-07"),
    ("/api/v1/notifications/telegram-link", "T-5-48"),
    ("/api/v1/notifications/calendar-feed", "T-5-49"),
    ("/api/v1/sync/changes", "T-5-20"),
    ("/api/v1/sync/pack", "T-5-20"),
];

#[test]
fn f09_r01_every_contract_path_is_served_or_listed_with_its_task() {
    let contract = contract_paths();
    let served: BTreeSet<String> = learning::api::route_paths()
        .into_iter()
        .filter(|path| *path != "/ready")
        .map(str::to_owned)
        .collect();
    let listed = learning::api::NOT_YET_SERVED
        .iter()
        .chain(&SLICE_5_NOT_SERVED);
    let waiting: BTreeSet<String> = listed
        .clone()
        .map(|(path, _)| *path)
        .map(str::to_owned)
        .collect();
    for path in &served {
        assert!(
            contract.contains(path),
            "{path} is served but not in the contract"
        );
        assert!(
            !waiting.contains(path),
            "{path} is served and still listed as waiting"
        );
    }
    for path in &contract {
        assert!(
            served.contains(path) || waiting.contains(path),
            "{path} is in the contract and is neither served nor listed"
        );
    }
    for &(path, task) in listed {
        assert!(
            contract.contains(path),
            "{path} is listed but not in the contract"
        );
        assert!(
            task.starts_with("T-2-") || task.starts_with("T-5-") || task == "common",
            "{path}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_a_graded_event_makes_the_lock_ask_practice_again() {
    use common::events::{SystemClock, handle_delivery};
    use learning::events::graded::GradedHandler;

    let api = Api::new().await;
    let user = Uuid::now_v7();
    let section = Uuid::now_v7();
    api.practice.open_exam(&[section]);
    assert!(api.lock.locked(user, section).await);
    api.practice.answer(Ok(Default::default()));
    // Fresh for five seconds: still locked from memory.
    assert!(api.lock.locked(user, section).await);

    let handler = GradedHandler::new("practice", Arc::new(SystemClock)).with_lock(api.lock.clone());
    let message = support::delivery(
        "practice.attempt.graded.v1",
        Uuid::now_v7(),
        Some(user),
        &support::graded_payload(user, Uuid::now_v7(), 1),
    );
    handle_delivery(
        &api.db.pool,
        "learning-graded",
        &message,
        &handler,
        &support::context(),
    )
    .await
    .unwrap();
    assert!(!api.lock.locked(user, section).await);
    assert_eq!(api.practice.calls(), 2);
}
