//! The progress screens and the exports (F12, F09-R04).

use common::events::{Outcome, handle_delivery};
use learning::events::model::{ACTIVATED_SUBJECT, ModelHandler};
use learning::identity::fake::FakeIdentity;
use learning::practice::{AttemptDetail, DetailError, DetailQuestion};
use learning::store::graded_events::{self, GradedEvent, Kind, Mode};
use serde_json::{Value, json};
use time::macros::{date, datetime};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::daily::{NOW, VN, standard};
use crate::support::grammar_sessions::at;
use crate::support::study::studied;
use crate::support::{
    self, Api, Reply, Seed, attempt_detail, context, delivery, detail_question, wrong_ids,
};

const OVERVIEW: &str = "/api/v1/progress/overview";
const LISTENING: &str = "/api/v1/progress/skills/listening";
const GRAMMAR: &str = "/api/v1/progress/grammar";
const PROGRESS_CSV: &str = "/api/v1/progress/export?format=csv";
const ERRORS_CSV: &str = "/api/v1/errors/export?format=csv";

/// One sitting of a section, as `practice` graded it.
#[derive(Clone)]
struct Sitting {
    section: Uuid,
    at: OffsetDateTime,
    raw: i32,
    band: Option<f64>,
    mode: &'static str,
    flags: &'static [&'static str],
    table: i32,
    source: &'static str,
    trust: &'static str,
}

/// An exam of an official test on a section of its own.
fn exam(at: OffsetDateTime, raw: i32, band: f64) -> Sitting {
    Sitting {
        section: Uuid::now_v7(),
        at,
        raw,
        band: Some(band),
        mode: "exam",
        flags: &[],
        table: 1,
        source: "official",
        trust: "official",
    }
}

fn detail_of(
    user: Uuid,
    attempt: Uuid,
    grade_version: i32,
    sitting: &Sitting,
    questions: Vec<DetailQuestion>,
) -> AttemptDetail {
    let mut detail = attempt_detail(
        user,
        attempt,
        grade_version,
        sitting.flags,
        questions,
        sitting.at + Duration::seconds(1),
    );
    detail.section_id = sitting.section;
    detail.mode = sitting.mode.to_owned();
    detail.submitted_at = Some(sitting.at);
    detail.max = Some(40);
    detail.band = sitting.band;
    detail.band_table_version = sitting.band.map(|_| sitting.table);
    detail.source_kind = Some(sitting.source.to_owned());
    detail.trust = Some(sitting.trust.to_owned());
    detail
}

/// Keeps the grading event in the inbox, as the consumer would.
async fn deliver(api: &Api, detail: &AttemptDetail) {
    let raw = detail.questions.iter().filter(|q| q.correct).count();
    let event = GradedEvent {
        event_id: Uuid::now_v7(),
        kind: if detail.grade_version > 1 {
            Kind::Regraded
        } else {
            Kind::Graded
        },
        attempt_id: detail.attempt_id,
        user_id: detail.user_id,
        grade_version: detail.grade_version,
        correction_id: (detail.grade_version > 1).then(Uuid::now_v7),
        skill: common::taxonomy::Skill::Listening,
        mode: if detail.mode == "exam" {
            Mode::Exam
        } else {
            Mode::Practice
        },
        section_ids: vec![detail.section_id],
        raw: i32::try_from(raw).unwrap(),
        band: detail.band,
        flags: detail.flags.clone(),
        wrong_question_ids: wrong_ids(detail),
        occurred_at: api.now(),
        received_at: api.now(),
    };
    let mut conn = api.db.pool.acquire().await.unwrap();
    graded_events::insert(&mut conn, &event).await.unwrap();
    api.practice.serve_detail(detail.clone());
}

async fn graded(api: &Api, user: Uuid, sitting: &Sitting) -> Uuid {
    let attempt = Uuid::now_v7();
    let questions = support::questions(40, 40 - sitting.raw);
    deliver(api, &detail_of(user, attempt, 1, sitting, questions)).await;
    project(api).await;
    attempt
}

async fn project(api: &Api) -> learning::progress::Report {
    learning::progress::run_once(&api.state).await
}

async fn json_of(api: &Api, user: Uuid, path: &str) -> Value {
    let reply = api.get_as(user, path).await;
    assert_eq!(reply.status, 200, "{path}: {}", reply.text());
    reply.json()
}

async fn listening_band(api: &Api, user: Uuid) -> Value {
    json_of(api, user, OVERVIEW).await["bands"][0].clone()
}

fn band(low: f64, high: f64, basis: &str, valid: u32, need: u32) -> Value {
    json!({
        "skill": "listening", "available": true, "band": {"low": low, "high": high},
        "basis": basis, "valid_exams": valid, "need_more": need,
    })
}

fn no_band(skill: &str, available: bool) -> Value {
    json!({
        "skill": skill, "available": available, "band": null,
        "basis": "none", "valid_exams": 0, "need_more": 2,
    })
}

async fn kept(api: &Api, attempt: Uuid) -> (i32, i32) {
    sqlx::query_as("SELECT grade_version, raw FROM progress_attempts WHERE attempt_id = $1")
        .bind(attempt)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f12_r01_exams_make_the_listening_band() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.target_band.overall = Some(6.5);
    profile.exam_date = Some(date!(2027 - 04 - 01));
    api.identity.answer(profile);

    let empty = json_of(&api, user, OVERVIEW).await;
    assert_eq!(
        empty["bands"],
        json!([
            no_band("listening", true),
            no_band("reading", false),
            no_band("writing", false),
            no_band("speaking", false),
        ])
    );
    assert_eq!(empty["next_action"], Value::Null);

    let now = at(NOW);
    let older = graded(&api, user, &exam(now - Duration::days(3), 23, 6.0)).await;
    assert_eq!(
        listening_band(&api, user).await,
        band(5.0, 7.0, "provisional", 1, 1)
    );
    let newer = graded(&api, user, &exam(now - Duration::days(1), 27, 6.5)).await;

    let overview = json_of(&api, user, OVERVIEW).await;
    assert_eq!(overview["bands"][0], band(6.0, 7.0, "estimate", 2, 0));
    assert_eq!(overview["overall"], Value::Null);
    assert_eq!(overview["overall_reason"], "NEEDS_FOUR_SKILLS");
    assert_eq!(overview["target_band"], 6.5);
    assert_eq!(overview["exam_in_days"], 22);
    assert_eq!(overview["week"]["goal_minutes"], 100);
    let sessions = api.db.count("SELECT count(*) FROM daily_sessions").await;
    assert_eq!(sessions, 0, "reading the overview plans nothing");

    let skill = json_of(&api, user, LISTENING).await;
    assert_eq!(
        skill,
        json!({
            "skill": "listening",
            "available": true,
            "points": [
                {"at": "2027-03-07T03:00:00Z", "attempt_id": older, "low": 5.5, "high": 6.5,
                 "counted": true, "excluded": null},
                {"at": "2027-03-09T03:00:00Z", "attempt_id": newer, "low": 6.0, "high": 7.0,
                 "counted": true, "excluded": null},
            ],
            "ai_points": [],
            "markers": [],
            "by_question_type": [
                {"question_type": "form_completion", "answered": 80, "correct": 50},
            ],
            "by_topic": [],
            "level": {
                "current": 1,
                "missing": [{"code": "NEXT_PART", "params": {"skill": "listening"}}],
            },
            "median_seconds_per_question": null,
            "compare": {
                "latest": {"attempt_id": newer, "at": "2027-03-09T03:00:00Z", "correct": 27,
                           "total": 40},
                "previous": {"attempt_id": older, "at": "2027-03-07T03:00:00Z", "correct": 23,
                             "total": 40},
            },
        })
    );

    let session = api.get_as(user, "/api/v1/daily-session").await;
    assert_eq!(session.status, 200, "{}", session.text());
    let first = session.json()["items"][0].clone();
    let next = json_of(&api, user, OVERVIEW).await["next_action"].clone();
    assert_eq!(
        next,
        json!({"kind": first["kind"], "reason": first["reason"]})
    );
}

#[tokio::test]
async fn f10_r12_the_weekly_goal_is_the_plan_in_force() {
    let api = Api::new().await;
    api.clock.set(at(NOW));
    let user = Uuid::now_v7();
    let goal = async || json_of(&api, user, OVERVIEW).await["week"]["goal_minutes"].clone();
    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.chosen_minutes = false;
    profile.chosen_days = false;
    profile.exam_date = Some(date!(2027 - 03 - 20));
    api.identity.answer(profile);
    assert_eq!(
        goal().await,
        120,
        "the proposal adds a session near the exam"
    );

    let saved = api
        .put_as(
            user,
            "/api/v1/study-plan",
            &json!({"sessions_per_week": 6, "minutes": 45}),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;

    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(goal().await, 270);
}

#[tokio::test]
async fn f12_r01_counted_marks_the_exams_the_estimate_uses() {
    let now = datetime!(2027-03-10 03:00 UTC);
    let api = support::study::api_in(VN, now).await;
    let user = Uuid::now_v7();
    for days in [70, 4, 3, 2, 1] {
        graded(&api, user, &exam(now - Duration::days(days), 27, 6.5)).await;
    }

    assert_eq!(
        listening_band(&api, user).await,
        band(6.0, 7.0, "estimate", 3, 0)
    );
    let skill = json_of(&api, user, &format!("{LISTENING}?range=all")).await;
    let read: Vec<(bool, &Value)> = skill["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|point| (point["counted"].as_bool().unwrap(), &point["excluded"]))
        .collect();
    let none = &Value::Null;
    assert_eq!(
        read,
        [
            (false, none),
            (false, none),
            (true, none),
            (true, none),
            (true, none)
        ]
    );
    let lines = csv_lines(&api.get_as(user, PROGRESS_CSV).await);
    let unused =
        "Kh\u{f4}ng,Kh\u{f4}ng thu\u{1ed9}c 3 b\u{e0}i m\u{1edb}i nh\u{1ea5}t trong 60 ng\u{e0}y";
    let expected: Vec<String> = [
        ("2026-12-30", unused),
        ("2027-03-06", unused),
        ("2027-03-07", "C\u{f3},"),
        ("2027-03-08", "C\u{f3},"),
        ("2027-03-09", "C\u{f3},"),
    ]
    .iter()
    .map(|(day, end)| format!("{day},Thi,27,40,6.5,{end}"))
    .collect();
    assert_eq!(lines[lines.len() - 5..], expected);
}

#[tokio::test]
async fn f10_r04_self_entered_band_until_a_real_result() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.current_band.listening = Some(5.5);
    profile.exam_date = Some((api.now() - Duration::days(3)).date());
    api.identity.answer(profile);

    let overview = json_of(&api, user, OVERVIEW).await;
    assert_eq!(overview["bands"][0], band(4.5, 6.5, "provisional", 0, 2));
    assert_eq!(overview["exam_in_days"], Value::Null, "a date that passed");

    graded(&api, user, &exam(api.now() - Duration::hours(1), 30, 7.0)).await;
    assert_eq!(
        listening_band(&api, user).await,
        band(6.0, 8.0, "provisional", 1, 1)
    );
}

#[tokio::test]
async fn f12_r01_only_the_first_attempt_of_a_test_counts() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let practice = Sitting {
        mode: "practice",
        band: None,
        ..exam(api.now() - Duration::days(2), 10, 0.0)
    };
    graded(&api, user, &practice).await;
    let again = Sitting {
        section: practice.section,
        ..exam(api.now() - Duration::days(1), 35, 8.0)
    };
    let attempt = graded(&api, user, &again).await;
    let made_by_ai = Sitting {
        source: "ai_made",
        trust: "unverified",
        ..exam(api.now() - Duration::hours(3), 35, 8.0)
    };
    let ai_attempt = graded(&api, user, &made_by_ai).await;

    assert_eq!(listening_band(&api, user).await, no_band("listening", true));
    let skill = json_of(&api, user, LISTENING).await;
    assert_eq!(skill["points"].as_array().unwrap().len(), 1, "no practice");
    assert_eq!(skill["points"][0]["attempt_id"], json!(attempt));
    assert_eq!(skill["points"][0]["excluded"], "retake");
    assert_eq!(skill["points"][0]["counted"], false);
    assert_eq!(skill["ai_points"][0]["attempt_id"], json!(ai_attempt));
    assert_eq!(skill["ai_points"][0]["counted"], false);
    assert_eq!(skill["ai_points"][0]["excluded"], Value::Null);
}

#[tokio::test]
async fn f12_r01_the_same_graded_event_twice_and_out_of_order() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let sitting = exam(api.now() - Duration::hours(2), 35, 8.0);
    let regrade = detail_of(user, attempt, 2, &sitting, support::questions(40, 5));
    deliver(&api, &regrade).await;
    assert_eq!(project(&api).await.filled, 1);
    let first = detail_of(user, attempt, 1, &sitting, support::questions(40, 20));
    deliver(&api, &first).await;
    let calls = api.practice.detail_calls().len();

    let report = project(&api).await;

    assert_eq!((report.filled, report.skipped), (0, 1));
    assert_eq!(api.practice.detail_calls().len(), calls, "nothing to ask");
    assert_eq!(kept(&api, attempt).await, (2, 35));
    let idle = project(&api).await;
    assert_eq!((idle.filled, idle.skipped, idle.failed), (0, 0, 0));
    assert_eq!(
        api.db.count("SELECT count(*) FROM progress_attempts").await,
        1
    );

    // The other order: the higher grade replaces the lower one.
    let second = Uuid::now_v7();
    let low = detail_of(user, second, 1, &sitting, support::questions(40, 20));
    deliver(&api, &low).await;
    project(&api).await;
    assert_eq!(kept(&api, second).await, (1, 20));
    let high = detail_of(user, second, 2, &sitting, support::questions(40, 10));
    deliver(&api, &high).await;
    project(&api).await;
    assert_eq!(kept(&api, second).await, (2, 30));
}

#[tokio::test]
async fn f12_r01_a_practice_outage_is_retried() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let attempt = Uuid::now_v7();
    let sitting = exam(api.now() - Duration::hours(2), 30, 7.0);
    let detail = detail_of(user, attempt, 1, &sitting, support::questions(40, 10));
    deliver(&api, &detail).await;
    api.practice
        .fail_detail(attempt, 1, DetailError::Unavailable);

    // The error log gives up or succeeds on its own: progress does not wait for it.
    api.sweep().await;
    assert_eq!(project(&api).await.failed, 1);
    let calls = api.practice.detail_calls().len();
    assert_eq!(project(&api).await.failed, 0, "waits before asking again");
    assert_eq!(api.practice.detail_calls().len(), calls);

    api.practice.serve_detail(detail);
    api.clock.advance(31);
    assert_eq!(project(&api).await.filled, 1);
    assert_eq!(kept(&api, attempt).await, (1, 30));

    // An attempt that `practice` does not know is dropped, not asked for again.
    let gone = Uuid::now_v7();
    let detail = detail_of(user, gone, 1, &sitting, support::questions(40, 10));
    deliver(&api, &detail).await;
    api.practice.fail_detail(gone, 1, DetailError::NotFound);
    assert_eq!(project(&api).await.skipped, 1);
    let idle = project(&api).await;
    assert_eq!((idle.filled, idle.skipped, idle.failed), (0, 0, 0));
    assert_eq!(
        api.db.count("SELECT count(*) FROM progress_attempts").await,
        1
    );
}

#[tokio::test]
async fn f12_r01_an_attempt_the_database_refuses_waits_like_an_outage() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    sqlx::query("ALTER TABLE progress_attempts ADD CONSTRAINT refuses CHECK (raw <> 30)")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let sitting = exam(api.now() - Duration::hours(2), 30, 7.0);
    let attempt = Uuid::now_v7();
    let detail = detail_of(user, attempt, 1, &sitting, support::questions(40, 10));
    deliver(&api, &detail).await;

    assert_eq!(project(&api).await.failed, 1);
    let calls = api.practice.detail_calls().len();
    assert_eq!(project(&api).await.failed, 0, "waits before asking again");
    assert_eq!(api.practice.detail_calls().len(), calls);

    sqlx::query("ALTER TABLE progress_attempts DROP CONSTRAINT refuses")
        .execute(&api.db.pool)
        .await
        .unwrap();
    api.clock.advance(31);
    assert_eq!(project(&api).await.filled, 1);
    assert_eq!(kept(&api, attempt).await, (1, 30));
}

#[tokio::test]
async fn f12_r04_accuracy_by_type_and_topic_and_compare() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let question = |number: i32, correct: bool, kind: &str, topic: Option<&str>| {
        let mut question = detail_question(number, correct, json!("secret-given"), &["secret-key"]);
        question.kind = Some(kind.to_owned());
        question.topic = topic.map(str::to_owned);
        question
    };
    let old = Sitting {
        mode: "practice",
        band: None,
        ..exam(api.now() - Duration::days(45), 1, 0.0)
    };
    let recent = Sitting {
        mode: "practice",
        band: None,
        ..exam(api.now() - Duration::days(2), 1, 0.0)
    };
    for sitting in [&old, &recent] {
        let questions = vec![
            question(1, true, "form_completion", Some("travel")),
            question(2, false, "form_completion", Some("travel")),
            question(3, false, "multiple_choice", None),
        ];
        deliver(
            &api,
            &detail_of(user, Uuid::now_v7(), 1, sitting, questions),
        )
        .await;
    }
    project(&api).await;

    let month = json_of(&api, user, &format!("{LISTENING}?range=30d")).await;
    assert_eq!(
        month["by_question_type"],
        json!([
            {"question_type": "form_completion", "answered": 2, "correct": 1},
            {"question_type": "multiple_choice", "answered": 1, "correct": 0},
        ])
    );
    assert_eq!(
        month["by_topic"],
        json!([{"topic": "travel", "answered": 2, "correct": 1}])
    );
    assert_eq!(month["compare"], Value::Null, "practice is not compared");
    assert_eq!(month["points"], json!([]));
    let all = json_of(&api, user, &format!("{LISTENING}?range=all")).await;
    assert_eq!(all["by_topic"][0]["answered"], 4);
    let default = json_of(&api, user, LISTENING).await;
    assert_eq!(default["by_topic"][0]["answered"], 4);

    let stored: String =
        sqlx::query_scalar("SELECT string_agg(row_to_json(p)::text, '') FROM progress_attempts p")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert!(!stored.contains("secret"), "counts only");

    let reading = json_of(&api, user, "/api/v1/progress/skills/reading").await;
    assert_eq!(
        reading,
        json!({
            "skill": "reading", "available": false, "points": [], "ai_points": [],
            "markers": [], "by_question_type": [], "by_topic": [], "level": null,
            "median_seconds_per_question": null, "compare": null,
        })
    );
    let unknown = api.get_as(user, "/api/v1/progress/skills/dancing").await;
    assert_eq!(unknown.status, 404);
    let range = api.get_as(user, &format!("{LISTENING}?range=1y")).await;
    assert_eq!(range.status, 422, "{}", range.text());
}

async fn activate(api: &Api, event: Uuid, task: &str, version: i32) -> Outcome {
    let payload = json!({"task": task, "profile_version": version});
    let message = delivery(ACTIVATED_SUBJECT, event, None, &payload);
    handle_delivery(
        &api.db.pool,
        "learning-models",
        &message,
        &ModelHandler,
        &context(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn f12_r01_markers_for_a_new_band_table_and_model() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    graded(&api, user, &exam(api.now() - Duration::days(5), 30, 7.0)).await;
    let newer = Sitting {
        table: 2,
        ..exam(api.now() - Duration::days(1), 30, 7.0)
    };
    graded(&api, user, &newer).await;

    let event = Uuid::now_v7();
    let first = activate(&api, event, "grade.writing", 3).await;
    let again = activate(&api, event, "grade.writing", 3).await;
    assert_eq!((first, again), (Outcome::Processed, Outcome::Duplicate));
    activate(&api, Uuid::now_v7(), "translate.sentences", 2).await;

    let kinds = |skill: &Value| -> Vec<String> {
        skill["markers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|marker| marker["kind"].as_str().unwrap().to_owned())
            .collect()
    };
    let listening = json_of(&api, user, LISTENING).await;
    assert_eq!(kinds(&listening), ["band_table_changed"]);
    assert_eq!(listening["markers"][0]["at"], listening["points"][1]["at"]);
    let writing = json_of(&api, user, "/api/v1/progress/skills/writing").await;
    assert_eq!(kinds(&writing), ["model_changed"]);
    let speaking = json_of(&api, user, "/api/v1/progress/skills/speaking").await;
    assert_eq!(kinds(&speaking), Vec::<String>::new());
}

#[tokio::test]
async fn f12_r05_grammar_counts_by_level_and_mastery() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    for (topic, mastery) in [("GR-2-04", "learning"), ("GR-4-01", "good_at_exercises")] {
        sqlx::query(
            "INSERT INTO grammar_mastery (user_id, topic_code, level, first_lesson_at, \
             level_changed_at, next_review_at, updated_at) VALUES ($1, $2, $3, $4, $4, $4, $4)",
        )
        .bind(user)
        .bind(topic)
        .bind(mastery)
        .bind(at(NOW))
        .execute(&api.db.pool)
        .await
        .unwrap();
    }

    let grammar = json_of(&api, user, GRAMMAR).await;

    let level = |level: i32, not_started: i32, learning: i32, good: i32| {
        json!({"level": level, "not_started": not_started, "learning": learning,
               "good_at_exercises": good, "usable": 0})
    };
    assert_eq!(
        grammar["levels"],
        json!([
            level(1, 1, 0, 0),
            level(2, 1, 1, 0),
            level(3, 0, 0, 0),
            level(4, 0, 0, 1),
        ])
    );
    assert_eq!(
        grammar["topics"][1],
        json!({
            "topic_code": "GR-2-04",
            "title": {"vi": "Chu diem GR-2-04", "en": "Articles: a, an, the"},
            "mastery": "learning",
            "next_review_at": NOW,
        })
    );
    assert_eq!(grammar["topics"][0]["mastery"], "not_started");
    assert_eq!(grammar["topics"][0]["next_review_at"], Value::Null);
}

#[tokio::test]
async fn f12_r07_week_and_month_follow_the_learner_zone() {
    // Half past midnight of Thursday 1 April in Vietnam, still 31 March in UTC.
    let now = datetime!(2027-03-31 17:30 UTC);
    let api = support::study::api_in(VN, now).await;
    let user = Uuid::now_v7();
    studied(
        &api,
        user,
        datetime!(2027-03-31 16:00 UTC),
        datetime!(2027-03-31 16:50 UTC),
    )
    .await;
    studied(
        &api,
        user,
        datetime!(2027-03-31 17:05 UTC),
        datetime!(2027-03-31 17:25 UTC),
    )
    .await;

    let overview = json_of(&api, user, OVERVIEW).await;

    let minutes = [0, 0, 50, 20, 0, 0, 0];
    let dates = [
        "2027-03-29",
        "2027-03-30",
        "2027-03-31",
        "2027-04-01",
        "2027-04-02",
        "2027-04-03",
        "2027-04-04",
    ];
    let days: Vec<Value> = dates
        .iter()
        .zip(minutes)
        .map(|(date, minutes)| json!({"date": date, "minutes": minutes}))
        .collect();
    assert_eq!(
        overview["week"],
        json!({"minutes": 70, "goal_minutes": 100, "days": days})
    );
    assert_eq!(
        overview["month"],
        json!([{"date": "2027-04-01", "minutes": 20, "goal_met": true}])
    );
}

fn attachment(reply: &Reply, kind: &str) {
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(reply.header("content-type").unwrap().starts_with(kind));
    let disposition = reply.header("content-disposition").unwrap();
    assert!(
        disposition.starts_with("attachment; filename="),
        "{disposition}"
    );
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
}

/// The lines of a CSV answer, after the checks of what a spreadsheet needs.
fn csv_lines(reply: &Reply) -> Vec<String> {
    attachment(reply, "text/csv");
    assert_eq!(&reply.bytes[..3], [0xEF, 0xBB, 0xBF], "byte order mark");
    let text = String::from_utf8(reply.bytes[3..].to_vec()).unwrap();
    let body = text.strip_suffix("\r\n").unwrap();
    body.split("\r\n").map(str::to_owned).collect()
}

#[tokio::test]
async fn f12_r02_csv_opens_as_vietnamese() {
    let now = datetime!(2027-03-10 03:00 UTC);
    let api = support::study::api_in(VN, now).await;
    let user = Uuid::now_v7();
    studied(
        &api,
        user,
        now - Duration::hours(2),
        now - Duration::hours(1),
    )
    .await;
    graded(&api, user, &exam(now - Duration::days(1), 27, 6.5)).await;
    let interrupted = Sitting {
        flags: &["INTERRUPTED"],
        ..exam(now - Duration::days(2), 23, 6.0)
    };
    graded(&api, user, &interrupted).await;
    graded(&api, user, &exam(now - Duration::days(400), 20, 5.5)).await;
    for days in [1, 400] {
        Seed::listening(user, now - Duration::days(days))
            .insert(&api.db)
            .await;
    }

    let progress = csv_lines(&api.get_as(user, PROGRESS_CSV).await);
    assert_eq!(
        progress,
        [
            "Ng\u{e0}y,S\u{1ed1} ph\u{fa}t",
            "2027-03-10,60",
            "",
            "Ng\u{e0}y,Ch\u{1ebf} \u{111}\u{1ed9},S\u{1ed1} c\u{e2}u \u{111}\u{fa}ng,T\u{1ed5}ng s\u{1ed1} c\u{e2}u,Band \u{1b0}\u{1edb}c l\u{1b0}\u{1ee3}ng,T\u{ed}nh v\u{e0}o band,L\u{fd} do kh\u{f4}ng t\u{ed}nh",
            "2027-03-08,Thi,23,40,6.0,Kh\u{f4}ng,B\u{1ecb} gi\u{e1}n \u{111}o\u{1ea1}n",
            "2027-03-09,Thi,27,40,6.5,C\u{f3},",
        ]
    );
    let errors = csv_lines(&api.get_as(user, ERRORS_CSV).await);
    assert_eq!(
        errors,
        [
            "Ng\u{e0}y,K\u{1ef9} n\u{103}ng,M\u{e3} l\u{1ed7}i,Nguy\u{ea}n nh\u{e2}n,S\u{1ed1} l\u{1ea7}n",
            "2027-03-09,Listening,\u{110}i\u{1ec1}n bi\u{1ec3}u m\u{1eab}u,C\u{1ea7}n ki\u{1ec3}m tra,1",
        ]
    );

    for path in [
        "/api/v1/progress/export",
        "/api/v1/progress/export?format=xml",
        "/api/v1/errors/export?format=",
    ] {
        let reply = api.get_as(user, path).await;
        assert_eq!(reply.status, 422, "{path}: {}", reply.text());
    }
}

#[tokio::test]
async fn f12_r02_an_export_stops_at_ten_thousand_rows() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO progress_attempts (user_id, attempt_id, section_id, skill, mode, \
         submitted_at, grade_version, raw, max, flags, by_type, by_topic) \
         SELECT $1, gen_random_uuid(), gen_random_uuid(), 'listening', 'practice', \
         $2 - make_interval(mins => n::int), 1, 1, 40, '{}', '[]', '[]' \
         FROM generate_series(1, 10001) AS n",
    )
    .bind(user)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();

    let lines = csv_lines(&api.get_as(user, PROGRESS_CSV).await);

    // Two header lines and the empty line between the blocks.
    assert_eq!(lines.len(), 10_003);
}

/// The page objects of a PDF file.
fn pages(pdf: &[u8]) -> usize {
    pdf.windows(12)
        .filter(|window| window.starts_with(b"/Type /Page") && window[11] != b's')
        .count()
}

#[tokio::test]
async fn f12_r02_pdf_has_vietnamese_text_and_an_embedded_font() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    for days in 0..80 {
        Seed::listening(user, api.now() - Duration::days(days))
            .insert(&api.db)
            .await;
    }

    let reply = api.get_as(user, "/api/v1/errors/export?format=pdf").await;

    attachment(&reply, "application/pdf");
    assert!(reply.bytes.starts_with(b"%PDF-"));
    let holds = |needle: &[u8]| reply.bytes.windows(needle.len()).any(|w| w == needle);
    assert!(holds(b"/FontFile2"), "the font travels with the file");
    assert!(holds(b"Roboto"));
    assert!(pages(&reply.bytes) >= 2, "a long list takes more pages");

    let progress = api.get_as(user, "/api/v1/progress/export?format=pdf").await;
    attachment(&progress, "application/pdf");
    assert_eq!(pages(&progress.bytes), 1);
}

#[tokio::test]
async fn f12_r01_user_a_never_sees_b() {
    let api = Api::new().await;
    standard(&api).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let now = at(NOW);
    graded(&api, a, &exam(now - Duration::days(1), 27, 6.5)).await;
    Seed::listening(a, now - Duration::days(1))
        .insert(&api.db)
        .await;
    studied(&api, a, now - Duration::hours(2), now - Duration::hours(1)).await;
    sqlx::query(
        "INSERT INTO grammar_mastery (user_id, topic_code, level, first_lesson_at, \
         level_changed_at, updated_at) VALUES ($1, 'GR-2-04', 'learning', $2, $2, $2)",
    )
    .bind(a)
    .bind(now)
    .execute(&api.db.pool)
    .await
    .unwrap();

    let overview = json_of(&api, b, OVERVIEW).await;
    assert_eq!(overview["bands"][0], no_band("listening", true));
    assert_eq!(overview["week"]["minutes"], 0);
    assert_eq!(overview["month"], json!([]));
    let skill = json_of(&api, b, LISTENING).await;
    assert_eq!(
        (
            &skill["points"],
            &skill["by_question_type"],
            &skill["compare"]
        ),
        (&json!([]), &json!([]), &Value::Null)
    );
    let grammar = json_of(&api, b, GRAMMAR).await;
    assert!(
        grammar["topics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|topic| topic["mastery"] == "not_started")
    );
    let progress = csv_lines(&api.get_as(b, PROGRESS_CSV).await);
    assert_eq!(progress.len(), 3, "{progress:?}");
    let errors = csv_lines(&api.get_as(b, ERRORS_CSV).await);
    assert_eq!(errors.len(), 1, "{errors:?}");

    // Nobody signed in reads nothing.
    for path in [OVERVIEW, LISTENING, GRAMMAR, PROGRESS_CSV, ERRORS_CSV] {
        let request = axum::http::Request::get(path)
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(api.send(request).await.status, 401, "{path}");
    }
}

/// Counts the statements sqlx logs on this thread.
#[derive(Clone, Default)]
struct Statements(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Statements {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if event.metadata().target() == "sqlx::query" {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

#[tokio::test]
#[ignore = "measures time; run by hand"]
async fn t5_12_measure_overview_and_skill() {
    use std::sync::atomic::Ordering::SeqCst;
    use tracing_subscriber::layer::SubscriberExt;

    let api = Api::new().await;
    let user = Uuid::now_v7();
    for attempts in [1, 500] {
        sqlx::query("DELETE FROM progress_attempts")
            .execute(&api.db.pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO progress_attempts (user_id, attempt_id, section_id, skill, mode, \
             submitted_at, grade_version, raw, max, band, band_table_version, flags, \
             source_kind, trust, by_type, by_topic) \
             SELECT $1, gen_random_uuid(), gen_random_uuid(), 'listening', 'exam', \
             $2 - make_interval(hours => n::int), 1, 30, 40, 7.0, 1, '{}', 'official', \
             'official', '[{\"type\":\"form_completion\",\"answered\":40,\"correct\":30}]', \
             '[{\"topic\":\"travel\",\"answered\":40,\"correct\":30}]' \
             FROM generate_series(1, $3::int) AS n",
        )
        .bind(user)
        .bind(api.now())
        .bind(attempts)
        .execute(&api.db.pool)
        .await
        .unwrap();
        // The first call asks `identity` for the profile and keeps it.
        json_of(&api, user, OVERVIEW).await;
        let statements = Statements::default();
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::registry().with(statements.clone()),
        );
        for path in [OVERVIEW.to_owned(), format!("{LISTENING}?range=all")] {
            statements.0.store(0, SeqCst);
            let started = std::time::Instant::now();
            let reply = api.get_as(user, &path).await;
            let taken = started.elapsed();
            assert_eq!(reply.status, 200, "{}", reply.text());
            println!(
                "{attempts} attempts, {path}: {taken:?}, {} statements, {} bytes",
                statements.0.load(SeqCst),
                reply.bytes.len()
            );
        }
    }
}
