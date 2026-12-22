//! The guided 20-minute listening session (F03-R01, R04, R18, R23; F07-R11).

#![cfg(test)]

use futures_util::future::join_all;
use learning::content::{LessonSource, ListeningPart};
use learning::dictionary::Source;
use learning::identity::fake::FakeIdentity;
use learning::practice::AttemptSummary;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::daily::{VN, new_key};
use crate::support::dictionary::load;
use crate::support::grammar_sessions::at;
use crate::support::{Api, Reply, attempt_detail, detail_question};

const SESSIONS: &str = "/api/v1/guided-sessions";
const LEVEL: &str = "/api/v1/listening/level";
const NOW: &str = "2027-03-10T03:00:00Z";
/// Ten words with a meaning, from the longest to the shortest.
const WORDS: [&str; 10] = [
    "accommodation",
    "registration",
    "membership",
    "furnished",
    "receipts",
    "deposit",
    "weekend",
    "library",
    "garden",
    "tenant",
];

async fn api() -> Api {
    let api = Api::new().await;
    api.clock.set(at(NOW));
    let file: String = WORDS
        .iter()
        .map(|word| {
            json!({"word": word, "pos": "noun", "lang_code": "en", "senses": [
                {"glosses": [format!("the meaning of {word}")]}
            ]})
            .to_string()
                + "\n"
        })
        .collect();
    load(
        &api.db.pool,
        Source::EnWiktionary,
        file.as_bytes(),
        api.now(),
    )
    .await
    .unwrap();
    api
}

/// A part of one of the learner's own tests, made `days` ago.
fn own(days: i64) -> ListeningPart {
    ListeningPart {
        test_id: Uuid::now_v7(),
        section_id: Uuid::now_v7(),
        version_id: Uuid::now_v7(),
        source: LessonSource::Own,
        level: None,
        has_transcript: true,
        done: false,
        created_at: at(NOW) - Duration::days(days),
        number: Some(1),
    }
}

fn ai_made(days: i64, level: i32) -> ListeningPart {
    ListeningPart {
        source: LessonSource::AiMade,
        level: Some(level),
        number: None,
        ..own(days)
    }
}

fn offer(api: &Api, user: Uuid, part: i32, lesson: &ListeningPart) {
    api.content.add_part(user, part, lesson.clone());
    api.content.set_sentences(
        lesson.section_id,
        &[
            "The deposit and the membership receipts.",
            "A furnished garden.",
        ],
    );
}

async fn start(api: &Api, user: Uuid) -> Reply {
    api.post_as(
        user,
        SESSIONS,
        &json!({"skill": "listening"}),
        Some(&new_key()),
    )
    .await
}

async fn started(api: &Api, user: Uuid) -> Value {
    let reply = start(api, user).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

fn path(session: &Value) -> String {
    format!("{SESSIONS}/{}", session["session_id"].as_str().unwrap())
}

fn id_of(session: &Value, name: &str) -> Uuid {
    Uuid::parse_str(session[name].as_str().unwrap()).unwrap()
}

async fn read(api: &Api, user: Uuid, session: &Value) -> Reply {
    api.get_as(user, &path(session)).await
}

async fn change(api: &Api, user: Uuid, session: &Value, etag: &str, body: &Value) -> Reply {
    let key = new_key();
    api.call_as(
        "PATCH",
        user,
        &path(session),
        Some(body),
        &[("If-Match", etag), ("Idempotency-Key", &key)],
    )
    .await
}

/// Changes the session from the version it has now.
async fn patch(api: &Api, user: Uuid, session: &Value, body: &Value) -> Reply {
    let etag = read(api, user, session).await.header("etag").unwrap();
    change(api, user, session, &etag, body).await
}

/// A practice attempt of `user` on `section_id`, as `practice` knows it.
fn attempt(api: &Api, user: Uuid, section_id: Uuid) -> Uuid {
    let attempt_id = Uuid::now_v7();
    api.practice.serve_summary(
        user,
        AttemptSummary {
            attempt_id,
            mode: "practice".to_owned(),
            skill: "listening".to_owned(),
            state: "practicing".to_owned(),
            section_id,
        },
    );
    attempt_id
}

/// `practice` graded the attempt: `correct` of `total` questions of `part` are right, and every
/// question of another part is wrong.
fn grade(
    api: &Api,
    user: Uuid,
    attempt_id: Uuid,
    section_id: Uuid,
    (part, correct, total): (i32, i32, i32),
) {
    let mut questions: Vec<_> = (0..total)
        .map(|index| {
            let number = (part - 1) * 10 + index + 1;
            detail_question(number, index < correct, json!("x"), &["key"])
        })
        .collect();
    let other = if part == 4 { 1 } else { part + 1 };
    questions.push(detail_question(
        (other - 1) * 10 + 1,
        false,
        json!("x"),
        &["key"],
    ));
    let mut detail = attempt_detail(user, attempt_id, 1, &[], questions, api.now());
    detail.section_id = section_id;
    detail.mode = "practice".to_owned();
    api.practice.serve_detail(detail);
}

/// Reports an attempt on the session, has it graded and finishes the session.
async fn complete(api: &Api, user: Uuid, session: &Value, score: (i32, i32)) {
    let section_id = id_of(session, "section_id");
    let attempt_id = attempt(api, user, section_id);
    let reply = patch(api, user, session, &json!({"attempt_id": attempt_id})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let part = i32::try_from(session["part"].as_i64().unwrap()).unwrap();
    grade(api, user, attempt_id, section_id, (part, score.0, score.1));
    let reply = patch(api, user, session, &json!({"finished": true})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["state"], "finished");
    api.clock.advance(60);
}

async fn open_part(api: &Api, user: Uuid) -> i64 {
    api.get_as(user, LEVEL).await.json()["open_part"]
        .as_i64()
        .unwrap()
}

fn headwords(session: &Value) -> Vec<String> {
    session["keywords"]
        .as_array()
        .unwrap()
        .iter()
        .map(|keyword| keyword["headword"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn f03_r01_first_session_is_part_1_of_the_oldest_unused_own_test() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (newer, oldest) = (own(2), own(9));
    for lesson in [&ai_made(30, 1), &newer, &oldest] {
        offer(&api, user, 1, lesson);
    }
    offer(&api, user, 2, &own(40));

    let reply = start(&api, user).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    assert_eq!(reply.header("etag").as_deref(), Some("\"1\""));
    let session = reply.json();
    assert_eq!(session["section_id"], json!(oldest.section_id));
    assert_eq!(session["test_id"], json!(oldest.test_id));
    assert_eq!(session["version_id"], json!(oldest.version_id));
    assert_eq!(session["part"], 1);
    assert_eq!(session["state"], "open");
    assert_eq!(session["step"], "keywords");
    assert_eq!(session["position_ms"], 0);
    assert_eq!(
        session["steps"],
        json!([
            {"step": "keywords", "minutes": 3},
            {"step": "listen", "minutes": 4},
            {"step": "diagnose", "minutes": 6},
            {"step": "fix", "minutes": 5},
            {"step": "wrap_up", "minutes": 2},
        ])
    );
    for name in ["attempt_id", "previous", "result"] {
        assert_eq!(session[name], Value::Null, "{name}");
    }
    assert_eq!(
        session["reason"],
        json!({"code": "NEXT_PART", "params": {"skill": "listening"}})
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM daily_sessions").await,
        0,
        "the daily session is not touched"
    );
}

#[tokio::test]
async fn f03_r04_an_ai_lesson_is_used_when_no_own_part_is_left() {
    let api = api().await;
    let user = Uuid::now_v7();
    let lesson = own(5);
    let (far, near) = (ai_made(30, 4), ai_made(1, 1));
    for found in [&lesson, &far, &near] {
        offer(&api, user, 1, found);
    }
    let session = started(&api, user).await;
    assert_eq!(session["section_id"], json!(lesson.section_id));
    complete(&api, user, &session, (1, 10)).await;

    let session = started(&api, user).await;
    assert_eq!(
        session["section_id"],
        json!(near.section_id),
        "the AI lesson of the learner's level"
    );

    let nobody = Uuid::now_v7();
    let reply = start(&api, nobody).await;
    assert_eq!(reply.status, 404, "{}", reply.text());
    assert_eq!(reply.code(), "NO_CONTENT");
    assert!(
        api.ai_media.compose_jobs().is_empty(),
        "nothing is composed"
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM guided_sessions WHERE state = 'open'")
            .await,
        1
    );
}

#[tokio::test]
async fn f03_r01_seventy_percent_opens_the_next_part() {
    let api = api().await;
    for (score, part) in [((7, 10), 2), ((6, 10), 1), ((4, 4), 1)] {
        let user = Uuid::now_v7();
        offer(&api, user, 1, &own(9));
        offer(&api, user, 1, &own(8));
        offer(&api, user, 2, &own(7));
        let session = started(&api, user).await;
        complete(&api, user, &session, score).await;
        assert_eq!(open_part(&api, user).await, part, "{score:?}");
        assert_eq!(started(&api, user).await["part"], part, "{score:?}");
    }

    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(9));
    offer(&api, user, 2, &own(8));
    offer(&api, user, 2, &own(7));
    let session = started(&api, user).await;
    complete(&api, user, &session, (5, 5)).await;
    let session = started(&api, user).await;
    assert_eq!(session["part"], 2);
    complete(&api, user, &session, (0, 10)).await;
    assert_eq!(
        open_part(&api, user).await,
        2,
        "a bad result closes nothing"
    );
    assert_eq!(started(&api, user).await["part"], 2);

    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(9));
    offer(&api, user, 1, &own(8));
    let session = started(&api, user).await;
    complete(&api, user, &session, (9, 10)).await;
    let session = started(&api, user).await;
    assert_eq!(session["part"], 1, "no lesson for part 2");

    let placed = api
        .post_as(
            user,
            "/api/v1/listening/placement",
            &json!({"skip": true}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(placed.json()["open_part"], 2, "{}", placed.text());
    assert_eq!(open_part(&api, Uuid::now_v7()).await, 1);
}

#[tokio::test]
async fn f03_r01_a_used_part_is_not_offered_again() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (first, second) = (own(9), own(8));
    offer(&api, user, 1, &first);
    offer(&api, user, 1, &second);

    let session = started(&api, user).await;
    let reply = patch(&api, user, &session, &json!({"finished": true})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    api.clock.advance(60);
    let again = started(&api, user).await;
    assert_eq!(
        again["section_id"],
        json!(first.section_id),
        "finished without an attempt, so not used"
    );
    complete(&api, user, &again, (1, 10)).await;
    let next = started(&api, user).await;
    assert_eq!(next["section_id"], json!(second.section_id));
    complete(&api, user, &next, (1, 10)).await;
    assert_eq!(start(&api, user).await.code(), "NO_CONTENT");
}

#[tokio::test]
async fn f07_r11_keywords_come_from_the_part_and_card_id_appears_after_the_card_is_made() {
    let api = api().await;
    let user = Uuid::now_v7();
    let lesson = own(3);
    api.content.add_part(user, 1, lesson.clone());
    api.content.set_sentences(
        lesson.section_id,
        &[
            "A tenant paid the deposit for accommodation near the garden.",
            "Unknownword registration, membership and furnished receipts at the weekend.",
            "The library and the tenant.",
        ],
    );
    let session = started(&api, user).await;
    assert_eq!(
        headwords(&session),
        [
            "deposit",
            "accommodation",
            "registration",
            "membership",
            "furnished",
            "receipts",
            "weekend",
            "library",
        ],
        "the 8 longest words with a meaning, in the order they appear"
    );
    assert_eq!(api.content.keyword_asks(), [(user, lesson.section_id, 1)]);
    let deposit = &session["keywords"][0];
    assert_eq!(
        deposit["meaning"],
        json!({"vi": null, "en": "the meaning of deposit"})
    );
    assert_eq!(deposit["card_id"], Value::Null);
    assert_eq!(
        api.db.count("SELECT count(*) FROM cards").await,
        0,
        "the service adds no card"
    );

    let card = api
        .post_as(
            user,
            "/api/v1/cards",
            &json!({"headword": "deposit"}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(card.status, 201, "{}", card.text());
    let now = read(&api, user, &session).await.json();
    assert_eq!(now["keywords"][0]["card_id"], card.json()["id"]);
    assert_eq!(now["keywords"][1]["card_id"], Value::Null);

    let other = Uuid::now_v7();
    offer(&api, other, 1, &own(3));
    let theirs = started(&api, other).await;
    assert!(
        theirs["keywords"]
            .as_array()
            .unwrap()
            .iter()
            .all(|keyword| keyword["card_id"].is_null()),
        "the card of somebody else"
    );
}

#[tokio::test]
async fn f03_r01_post_twice_and_in_parallel_gives_one_open_session() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(3));
    offer(&api, user, 1, &own(2));
    let replies = join_all((0..8).map(|_| start(&api, user))).await;
    let created = replies.iter().filter(|reply| reply.status == 201).count();
    let found = replies.iter().filter(|reply| reply.status == 200).count();
    assert_eq!((created, found), (1, 7));
    let first = replies[0].json()["session_id"].clone();
    assert!(
        replies
            .iter()
            .all(|reply| reply.json()["session_id"] == first)
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM guided_sessions").await,
        1
    );

    let key = new_key();
    let body = json!({"skill": "listening"});
    let other = Uuid::now_v7();
    offer(&api, other, 1, &own(3));
    let made = api.post_as(other, SESSIONS, &body, Some(&key)).await;
    patch(&api, other, &made.json(), &json!({"step": "listen"})).await;
    let replay = api.post_as(other, SESSIONS, &body, Some(&key)).await;
    assert_eq!(replay.status, 201);
    assert_eq!(replay.json(), made.json());
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(replay.header("etag").as_deref(), Some("\"2\""));
}

#[tokio::test]
async fn f03_r01_leaving_and_coming_back_returns_the_same_step() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(3));
    let session = started(&api, user).await;
    let reply = patch(
        &api,
        user,
        &session,
        &json!({"step": "listen", "position_ms": 42_000}),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("etag").as_deref(), Some("\"2\""));

    api.clock.advance(3 * 86_400);
    let back = start(&api, user).await;
    assert_eq!(back.status, 200, "{}", back.text());
    assert_eq!(back.header("etag").as_deref(), Some("\"2\""));
    assert_eq!(back.json()["session_id"], session["session_id"]);
    assert_eq!(back.json()["step"], "listen");
    assert_eq!(back.json()["position_ms"], 42_000);

    let same = patch(&api, user, &session, &json!({"step": "listen"})).await;
    assert_eq!(same.json()["position_ms"], 42_000, "the same step");
    let moved = patch(&api, user, &session, &json!({"step": "wrap_up"})).await;
    assert_eq!(moved.json()["step"], "wrap_up");
    assert_eq!(moved.json()["position_ms"], 0);
    let back = patch(&api, user, &session, &json!({"step": "keywords"})).await;
    assert_eq!(back.status, 200, "any step, back too: {}", back.text());
    let placed = patch(&api, user, &session, &json!({"position_ms": 86_400_000})).await;
    assert_eq!(placed.json()["position_ms"], 86_400_000);
    assert_eq!(placed.json()["step"], "keywords");
}

#[tokio::test]
async fn f03_r01_a_session_of_a_withdrawn_section_is_closed_and_a_new_one_made() {
    let api = api().await;
    let user = Uuid::now_v7();
    let (first, second) = (own(9), own(8));
    offer(&api, user, 1, &first);
    offer(&api, user, 1, &second);
    let session = started(&api, user).await;

    api.content.lessons_down(true);
    let held = start(&api, user).await;
    assert_eq!(held.status, 200, "content is down: {}", held.text());
    assert_eq!(held.json()["session_id"], session["session_id"]);
    let nothing = start(&api, Uuid::now_v7()).await;
    assert_eq!(nothing.status, 503, "{}", nothing.text());
    assert!(nothing.header("retry-after").is_some());

    api.content.lessons_down(false);
    api.content.withdraw(first.section_id);
    let fresh = started(&api, user).await;
    assert_eq!(fresh["section_id"], json!(second.section_id));
    let old = read(&api, user, &session).await.json();
    assert_eq!(old["state"], "finished");
    assert_eq!(old["result"], Value::Null);
}

#[tokio::test]
async fn f03_r01_if_match_and_key_rules() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(3));
    let reply = start(&api, user).await;
    let session = reply.json();
    let listen = json!({"step": "listen"});

    let keyless = api
        .post_as(user, SESSIONS, &json!({"skill": "listening"}), None)
        .await;
    assert_eq!(keyless.code(), "IDEMPOTENCY_KEY_REQUIRED");
    for (body, field) in [
        (json!({"skill": "reading"}), "skill"),
        (json!({}), "skill"),
        (json!({"skill": "listening", "part": 2}), "part"),
    ] {
        let refused = api.post_as(user, SESSIONS, &body, Some(&new_key())).await;
        assert_eq!(refused.status, 422, "{}", refused.text());
        assert_eq!(refused.json()["errors"][0]["field"], field);
    }

    let key = new_key();
    let without = api
        .call_as(
            "PATCH",
            user,
            &path(&session),
            Some(&listen),
            &[("Idempotency-Key", &key)],
        )
        .await;
    assert_eq!(without.status, 400, "{}", without.text());
    let keyless = api
        .call_as(
            "PATCH",
            user,
            &path(&session),
            Some(&listen),
            &[("If-Match", "\"1\"")],
        )
        .await;
    assert_eq!(keyless.code(), "IDEMPOTENCY_KEY_REQUIRED");

    let headers = [("If-Match", "W/\"1\""), ("Idempotency-Key", key.as_str())];
    let first = api
        .call_as("PATCH", user, &path(&session), Some(&listen), &headers)
        .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let replay = api
        .call_as("PATCH", user, &path(&session), Some(&listen), &headers)
        .await;
    assert_eq!(replay.json(), first.json());
    assert_eq!(
        replay.header("idempotent-replayed").as_deref(),
        Some("true")
    );
    assert_eq!(replay.header("etag").as_deref(), Some("\"2\""));
    let stale = change(&api, user, &session, "\"1\"", &listen).await;
    assert_eq!(stale.status, 412, "{}", stale.text());
    assert_eq!(stale.code(), "PRECONDITION_FAILED");

    for (body, field) in [
        (json!({}), "body"),
        (json!({"state": "finished"}), "state"),
        (json!({"step": "sleep"}), "step"),
        (json!({"step": null}), "step"),
        (json!({"position_ms": -1}), "position_ms"),
        (json!({"position_ms": 86_400_001}), "position_ms"),
        (json!({"attempt_id": "nine"}), "attempt_id"),
        (json!({"finished": false}), "finished"),
    ] {
        let refused = change(&api, user, &session, "\"2\"", &body).await;
        assert_eq!(refused.status, 422, "{body}: {}", refused.text());
        assert_eq!(refused.json()["errors"][0]["field"], field, "{body}");
    }

    let done = change(&api, user, &session, "\"2\"", &json!({"finished": true})).await;
    assert_eq!(done.status, 200, "{}", done.text());
    for (body, field) in [
        (json!({"finished": true}), "finished"),
        (json!({"position_ms": 5, "step": "fix"}), "step"),
    ] {
        let late = change(&api, user, &session, "\"3\"", &body).await;
        assert_eq!(late.status, 422, "{}", late.text());
        assert_eq!(
            late.json()["errors"][0],
            json!({"field": field, "code": "ALREADY_FINISHED"})
        );
    }
}

#[tokio::test]
async fn f03_r01_attempt_id_must_be_the_callers_practice_attempt_on_that_section() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(3));
    let session = started(&api, user).await;
    let section_id = id_of(&session, "section_id");
    let summary = |mode: &str, skill: &str| {
        let attempt_id = Uuid::now_v7();
        api.practice.serve_summary(
            user,
            AttemptSummary {
                attempt_id,
                mode: mode.to_owned(),
                skill: skill.to_owned(),
                state: "created".to_owned(),
                section_id,
            },
        );
        attempt_id
    };
    let theirs = attempt(&api, Uuid::now_v7(), section_id);
    let elsewhere = attempt(&api, user, Uuid::now_v7());

    for (attempt_id, status) in [
        (theirs, 404),
        (elsewhere, 404),
        (Uuid::now_v7(), 404),
        (summary("exam", "listening"), 422),
        (summary("practice", "reading"), 422),
    ] {
        let reply = patch(&api, user, &session, &json!({"attempt_id": attempt_id})).await;
        assert_eq!(reply.status, status, "{}", reply.text());
        if status == 422 {
            assert_eq!(reply.json()["errors"][0]["field"], "attempt_id");
        }
    }
    let good = summary("practice", "listening");
    api.practice.summaries_down(true);
    let down = patch(&api, user, &session, &json!({"attempt_id": good})).await;
    assert_eq!(down.status, 503, "{}", down.text());
    api.practice.summaries_down(false);
    let unchanged = read(&api, user, &session).await;
    assert_eq!(unchanged.json()["attempt_id"], Value::Null);
    assert_eq!(unchanged.header("etag").as_deref(), Some("\"1\""));

    let reply = patch(&api, user, &session, &json!({"attempt_id": good})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["attempt_id"], json!(good));
}

#[tokio::test]
async fn f03_r23_result_and_previous_appear_after_grading() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(9));
    offer(&api, user, 1, &own(8));
    let session = started(&api, user).await;
    let section_id = id_of(&session, "section_id");
    let attempt_id = attempt(&api, user, section_id);
    let reply = patch(&api, user, &session, &json!({"attempt_id": attempt_id})).await;
    assert_eq!(reply.json()["result"], Value::Null, "{}", reply.text());

    grade(&api, user, attempt_id, section_id, (1, 6, 10));
    let graded = read(&api, user, &session).await;
    assert_eq!(graded.json()["result"], json!({"correct": 6, "total": 10}));
    assert_eq!(
        graded.header("etag").as_deref(),
        Some("\"2\""),
        "storing a result changes no version"
    );

    let other = attempt(&api, user, section_id);
    let reply = patch(&api, user, &session, &json!({"attempt_id": other})).await;
    assert_eq!(reply.json()["result"], Value::Null, "a new attempt");
    grade(&api, user, other, section_id, (1, 5, 10));
    let done = patch(&api, user, &session, &json!({"finished": true})).await;
    assert_eq!(done.json()["result"], json!({"correct": 5, "total": 10}));
    api.clock.advance(60);

    let next = started(&api, user).await;
    assert_eq!(next["previous"], json!({"correct": 5, "total": 10}));
    assert_eq!(next["result"], Value::Null);
}

#[tokio::test]
async fn f03_r23_a_result_of_another_section_or_of_an_exam_is_not_counted() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(9));
    let session = started(&api, user).await;
    let section_id = id_of(&session, "section_id");
    let attempt_id = attempt(&api, user, section_id);
    patch(&api, user, &session, &json!({"attempt_id": attempt_id})).await;
    grade(&api, user, attempt_id, Uuid::now_v7(), (1, 9, 10));
    assert_eq!(
        read(&api, user, &session).await.json()["result"],
        Value::Null
    );
}

#[tokio::test]
async fn f03_r23_exam_open_locks_all_three_routes() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(3));
    let session = started(&api, user).await;
    api.practice.open_exam(&[Uuid::now_v7()]);
    api.clock.advance(10);
    for reply in [
        start(&api, user).await,
        read(&api, user, &session).await,
        change(&api, user, &session, "\"1\"", &json!({"step": "listen"})).await,
    ] {
        assert_eq!(reply.status, 409, "{}", reply.text());
        assert_eq!(reply.code(), "EXAM_IN_PROGRESS");
        assert!(!reply.text().contains("deposit"));
    }
}

#[tokio::test]
async fn f03_r01_user_b_gets_404_for_user_a_session() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(3));
    let session = started(&api, user).await;
    let other = Uuid::now_v7();
    assert_eq!(read(&api, other, &session).await.status, 404);
    let reply = change(&api, other, &session, "\"1\"", &json!({"step": "listen"})).await;
    assert_eq!(reply.status, 404, "{}", reply.text());
    let missing = api.get_as(user, &format!("{SESSIONS}/nine")).await;
    assert_eq!(missing.status, 404);
    assert_eq!(read(&api, user, &session).await.json()["step"], "keywords");
}

#[tokio::test]
async fn f03_r01_the_reason_says_why_listening_now() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(9));
    offer(&api, user, 1, &own(8));
    let session = started(&api, user).await;
    complete(&api, user, &session, (1, 10)).await;
    api.clock.advance(7 * 86_400);
    let session = started(&api, user).await;
    assert_eq!(
        session["reason"],
        json!({"code": "SKILL_NOT_SEEN", "params": {"skill": "listening", "days": 7}})
    );

    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.weakest_skill = Some("listening".to_owned());
    api.identity.answer(profile);
    let weak = Uuid::now_v7();
    offer(&api, weak, 1, &own(9));
    assert_eq!(
        started(&api, weak).await["reason"],
        json!({"code": "WEAK_SKILL", "params": {"skill": "listening"}})
    );
}

#[tokio::test]
async fn f03_r01_a_finished_session_counts_as_listening_in_the_daily_session() {
    let api = api().await;
    let user = Uuid::now_v7();
    offer(&api, user, 1, &own(9));
    let session = started(&api, user).await;
    complete(&api, user, &session, (1, 10)).await;
    api.clock.advance(86_400);
    let now: OffsetDateTime = api.now();
    let mut conn = api.db.pool.acquire().await.unwrap();
    let heard = learning::store::daily::last_listening(&mut conn, user, now)
        .await
        .unwrap();
    assert!(heard.is_some());
    let active = learning::store::daily::last_activity_before(&mut conn, user, now)
        .await
        .unwrap();
    assert_eq!(active, heard);
}
