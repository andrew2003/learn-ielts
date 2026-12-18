//! Grammar "Today", the repeated errors counted in the learner's own days, the order, the search
//! and the step back (F08-R02, F08-R03, F08-R11).

#![cfg(test)]

use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::Api;
use crate::support::daily::{
    Flags, NOW, STANDARD, VN, catalog, kinds, learn, new_key, place_at, seed_instance, seed_issue,
    seed_wrong, seed_wrongs, standard, today,
};
use crate::support::grammar_sessions::{
    TOPIC, at, begin, exercises, finish, standing, start_topic, walk_to_wrap_up,
};

const TODAY: &str = "/api/v1/grammar/today";
const THREE: [&str; 3] = [
    "2027-03-06T03:00:00Z",
    "2027-03-08T03:00:00Z",
    "2027-03-10T01:00:00Z",
];

fn first(today: &Value) -> &Value {
    &today["items"][0]
}

#[tokio::test]
async fn f08_r03_three_errors_in_seven_days_is_a_repeated_error() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &THREE).await;
    let body = today(&api, user).await;
    let item = first(&body);
    assert_eq!(item["kind"], "repeated_error");
    assert_eq!(item["topic_code"], "GR-2-04");
    assert_eq!(
        item["title"],
        json!({"vi": "Chu diem GR-2-04", "en": "Articles: a, an, the"})
    );
    assert_eq!(item["mastery"], "not_started");
    assert_eq!(item["minutes"], 8);
    assert_eq!(
        item["reason"],
        json!({"code": "REPEATED_ERROR", "params": {
            "count": 3, "days": 7, "error_code": "ART-01", "topic_code": "GR-2-04"}})
    );
    assert_eq!(body["resume"], Value::Null);
}

#[tokio::test]
async fn f08_r03_two_errors_are_not_enough() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &THREE[..2]).await;
    let found = kinds(&today(&api, user).await);
    assert!(
        found.iter().all(|(kind, _)| kind != "repeated_error"),
        "{found:?}"
    );
}

/// Now is 01:00 on 2027-03-10 in Vietnam, 18:00 UTC the day before.
const LATE: &str = "2027-03-09T18:00:00Z";
const INSIDE: [&str; 3] = [
    "2027-03-03T17:00:01Z",
    "2027-03-05T03:00:00Z",
    "2027-03-09T10:00:00Z",
];
const OUTSIDE: [&str; 2] = ["2027-03-03T16:59:59Z", "2027-03-01T03:00:00Z"];

fn count_of(body: &Value) -> Option<i64> {
    first(body)["reason"]["params"]["count"].as_i64()
}

#[tokio::test]
async fn f08_r03_the_boundary_is_the_learners_midnight_not_utc() {
    let api = Api::new().await;
    standard(&api).await;
    api.clock.set(at(LATE));
    api.profile(VN, 30);
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &INSIDE).await;
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &OUTSIDE).await;
    assert_eq!(count_of(&today(&api, user).await), Some(3));

    // The same instants in New York: the window starts 12 hours later in the day count.
    api.profile("America/New_York", 30);
    api.clock.advance(6 * 60);
    assert_eq!(count_of(&today(&api, user).await), Some(4));
}

#[tokio::test]
async fn f08_r03_a_short_dst_day_does_not_shift_the_window_by_an_hour() {
    let api = Api::new().await;
    standard(&api).await;
    // 2027-03-14 has 23 hours in New York. Now is 2027-03-15 12:00 local (EDT, 16:00 UTC), so
    // the window starts at the local midnight of 2027-03-09 (EST): 05:00 UTC.
    api.clock.set(at("2027-03-15T16:00:00Z"));
    api.profile("America/New_York", 30);
    let user = Uuid::now_v7();
    seed_wrongs(
        &api,
        user,
        "GR-2-04",
        "ART-01",
        &[
            "2027-03-09T05:00:01Z",
            "2027-03-12T05:00:00Z",
            "2027-03-15T05:00:00Z",
        ],
    )
    .await;
    assert_eq!(count_of(&today(&api, user).await), Some(3));
    // One second before the local midnight: outside, even though 7 x 24 hours from the start of
    // today would still hold it.
    let other = Uuid::now_v7();
    seed_wrongs(
        &api,
        other,
        "GR-2-04",
        "ART-01",
        &[
            "2027-03-09T04:59:59Z",
            "2027-03-09T04:30:00Z",
            "2027-03-12T05:00:00Z",
        ],
    )
    .await;
    assert!(
        kinds(&today(&api, other).await)
            .iter()
            .all(|(kind, _)| kind != "repeated_error")
    );
}

#[tokio::test]
async fn f08_r03_three_errors_split_across_the_boundary_do_not_count() {
    let api = Api::new().await;
    standard(&api).await;
    api.clock.set(at(LATE));
    api.profile(VN, 30);
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &INSIDE[..2]).await;
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &OUTSIDE[..1]).await;
    assert!(
        kinds(&today(&api, user).await)
            .iter()
            .all(|(kind, _)| kind != "repeated_error")
    );
}

#[tokio::test]
async fn f08_r03_unknown_tz_or_identity_down_uses_the_default_zone_and_still_answers_200() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &THREE).await;
    api.profile("Mars/Olympus_Mons", 30);
    assert_eq!(count_of(&today(&api, user).await), Some(3));
    api.identity.down(true);
    api.clock.advance(3600);
    assert_eq!(count_of(&today(&api, user).await), Some(3));
    // No profile at all: identity does not know the learner.
    let api = Api::new().await;
    standard(&api).await;
    seed_wrongs(&api, user, "GR-2-04", "ART-01", &THREE).await;
    assert_eq!(count_of(&today(&api, user).await), Some(3));
}

#[tokio::test]
async fn f08_r03_disputed_and_needs_check_and_removed_errors_do_not_count() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    seed_issue(&api, user, "GR-2-04", "ART-01", THREE[0], false, false).await;
    seed_issue(&api, user, "GR-2-04", "ART-01", THREE[1], false, false).await;
    seed_issue(&api, user, "GR-2-04", "ART-01", THREE[2], false, false).await;
    assert_eq!(count_of(&today(&api, user).await), Some(3));
    for (disputed, needs_check) in [(true, false), (false, true)] {
        let other = Uuid::now_v7();
        seed_issue(&api, other, "GR-2-04", "ART-01", THREE[0], false, false).await;
        seed_issue(&api, other, "GR-2-04", "ART-01", THREE[1], false, false).await;
        seed_issue(
            &api,
            other,
            "GR-2-04",
            "ART-01",
            THREE[2],
            disputed,
            needs_check,
        )
        .await;
        let found = kinds(&today(&api, other).await);
        assert!(
            found.iter().all(|(kind, _)| kind != "repeated_error"),
            "{disputed} {needs_check}"
        );
    }
    // The error log: three rows count, a removed, excluded or disputed one does not.
    let log = Uuid::now_v7();
    for when in &THREE[..2] {
        seed_instance(&api, log, "ART-01", when, None, Flags::default()).await;
    }
    seed_instance(&api, log, "ART-01", THREE[2], None, Flags::default()).await;
    assert_eq!(count_of(&today(&api, log).await), Some(3));
    for (excluded, disputed, removed) in [
        (Some("GUESSED_NOT_A_REASON"), false, false),
        (Some("DISPUTED"), false, false),
        (None, true, false),
        (None, false, true),
    ] {
        let other = Uuid::now_v7();
        seed_instance(&api, other, "ART-01", THREE[0], None, Flags::default()).await;
        seed_instance(&api, other, "ART-01", THREE[1], None, Flags::default()).await;
        if excluded == Some("GUESSED_NOT_A_REASON") {
            continue;
        }
        let flags = Flags {
            excluded,
            disputed,
            removed,
        };
        seed_instance(&api, other, "ART-01", THREE[2], None, flags).await;
        let found = kinds(&today(&api, other).await);
        assert!(
            found.iter().all(|(kind, _)| kind != "repeated_error"),
            "{excluded:?} {disputed} {removed}"
        );
    }
}

#[tokio::test]
async fn f08_r03_a_reported_exercise_leaves_the_count() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    let mut answers = Vec::new();
    for when in THREE {
        answers.push(seed_wrong(&api, user, "GR-2-04", "ART-01", when).await);
    }
    assert_eq!(count_of(&today(&api, user).await), Some(3));
    let exercise: Uuid =
        sqlx::query_scalar("SELECT exercise_id FROM grammar_answers WHERE answer_id = $1")
            .bind(answers[0])
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    let reply = api
        .post_as(
            user,
            &format!("/api/v1/grammar/exercises/{exercise}/report"),
            &json!({"reason": "wrong_answer"}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(reply.status, 204, "{}", reply.text());
    // All three answers were to the same exercise, so all of them left the count.
    assert!(
        kinds(&today(&api, user).await)
            .iter()
            .all(|(kind, _)| kind != "repeated_error")
    );
}

#[tokio::test]
async fn f08_r03_errors_of_user_b_never_reach_user_a() {
    let api = Api::new().await;
    standard(&api).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    seed_wrongs(&api, b, "GR-2-04", "ART-01", &THREE).await;
    assert!(
        kinds(&today(&api, a).await)
            .iter()
            .all(|(kind, _)| kind != "repeated_error")
    );
    assert_eq!(count_of(&today(&api, b).await), Some(3));
}

#[tokio::test]
async fn f08_r03_a_code_with_no_topic_gives_no_item() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    seed_wrongs(&api, user, "GR-2-04", "XYZ-09", &THREE).await;
    let found = kinds(&today(&api, user).await);
    assert!(
        found.iter().all(|(kind, _)| kind != "repeated_error"),
        "{found:?}"
    );
}

#[tokio::test]
async fn f08_r03_today_orders_repeated_then_reviews_then_one_new_lesson_each_topic_once() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    learn(&api, user, "GR-1-01").await;
    learn(&api, user, "GR-2-04").await;
    api.clock.advance(3 * 86_400);
    // GR-2-04 is due and also the topic of a repeated code: it is only the repeated item.
    seed_wrongs(
        &api,
        user,
        "GR-2-04",
        "ART-01",
        &[
            "2027-03-12T03:00:00Z",
            "2027-03-12T04:00:00Z",
            "2027-03-12T05:00:00Z",
        ],
    )
    .await;
    let found = kinds(&today(&api, user).await);
    assert_eq!(
        found,
        [
            ("repeated_error".to_owned(), "GR-2-04".to_owned()),
            ("review".to_owned(), "GR-1-01".to_owned()),
            ("new_lesson".to_owned(), "GR-2-05".to_owned()),
        ]
    );
    let body = today(&api, user).await;
    assert_eq!(body["items"][1]["reason"]["code"], "REVIEW_DUE");
    assert_eq!(body["items"][1]["mastery"], "learning");
    assert_eq!(
        body["items"][2]["reason"],
        json!({"code": "NEXT_TOPIC", "params": {"topic_code": "GR-2-05"}})
    );
}

#[tokio::test]
async fn f08_r03_new_lesson_follows_the_order_and_the_placed_level_and_a_skipped_check_loses_no_topic()
 {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    assert_eq!(
        kinds(&today(&api, user).await),
        [("new_lesson".to_owned(), "GR-1-01".to_owned())]
    );
    // A custom order puts GR-4-01 first.
    let reply = api
        .put_as(
            user,
            "/api/v1/grammar/order",
            &json!({"mode": "custom", "topic_codes": ["GR-4-01"]}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(kinds(&today(&api, user).await)[0].1, "GR-4-01");
    // A learner placed at level 2 starts at level 2 or above, in their order.
    let placed = Uuid::now_v7();
    place_at(&api, placed, 2).await;
    assert_eq!(kinds(&today(&api, placed).await)[0].1, "GR-2-04");
    // When every topic from the placed level on is started, the lower ones come back.
    learn(&api, placed, "GR-2-04").await;
    learn(&api, placed, "GR-2-05").await;
    learn(&api, placed, "GR-4-01").await;
    let found = kinds(&today(&api, placed).await);
    assert!(
        found.contains(&("new_lesson".to_owned(), "GR-1-01".to_owned())),
        "{found:?}"
    );
}

#[tokio::test]
async fn f08_r03_resume_is_the_open_lesson_or_review_not_a_game() {
    let api = Api::new().await;
    crate::support::grammar_sessions::eight(&api).await;
    api.clock.set(at(NOW));
    let user = Uuid::now_v7();
    let session = begin(&api, user, "lesson").await;
    let body = today(&api, user).await;
    assert_eq!(
        body["resume"],
        json!({"session_id": session["session_id"], "topic_code": TOPIC, "step": "examples"})
    );
    walk_to_wrap_up(&api, user, &session).await;
    assert_eq!(today(&api, user).await["resume"]["step"], "wrap_up");
    // A game session is never offered, whatever its time.
    sqlx::query(
        "INSERT INTO grammar_sessions (session_id, user_id, topic_code, mode, lesson_version, \
         step, state, started_at, updated_at) \
         VALUES ($1, $2, $3, 'game_reorder', 1, 'practice', 'open', $4, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .bind(TOPIC)
    .bind(api.now() + time::Duration::hours(1))
    .execute(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        today(&api, user).await["resume"]["session_id"],
        session["session_id"]
    );
    let done = finish(&api, user, &session).await;
    assert_eq!(done.status, 200);
    assert_eq!(today(&api, user).await["resume"], Value::Null);
}

#[tokio::test]
async fn f08_r03_a_topic_without_a_published_lesson_is_never_an_item() {
    let api = Api::new().await;
    standard(&api).await;
    sqlx::query("UPDATE grammar_lessons SET state = 'retired', retired_at = now() WHERE topic_code = 'GR-1-01'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let user = Uuid::now_v7();
    assert_eq!(kinds(&today(&api, user).await)[0].1, "GR-2-04");
    let reply = api.get_as(user, TODAY).await;
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
}

// ---------------------------------------------------------------------------------------------

fn codes_of(reply: &Value, key: &str) -> Vec<String> {
    reply[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            item.as_str()
                .unwrap_or_else(|| item["code"].as_str().unwrap())
                .to_owned()
        })
        .collect()
}

#[tokio::test]
async fn f08_r02_set_order_custom_map_errors_first_and_the_answer_lists_all_topics() {
    let api = Api::new().await;
    standard(&api).await;
    let user = Uuid::now_v7();
    let put = |body: Value| {
        let (api, user) = (&api, user);
        async move {
            api.put_as(user, "/api/v1/grammar/order", &body, Some(&new_key()))
                .await
        }
    };
    let reply = put(json!({"mode": "custom", "topic_codes": ["GR-4-01", "GR-2-05"]})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["mode"], "custom");
    assert_eq!(
        codes_of(&reply.json(), "topic_codes"),
        ["GR-4-01", "GR-2-05", "GR-1-01", "GR-2-04"]
    );
    let reply = put(json!({"mode": "map"})).await;
    assert_eq!(
        codes_of(&reply.json(), "topic_codes"),
        ["GR-1-01", "GR-2-04", "GR-2-05", "GR-4-01"]
    );
    seed_wrongs(&api, user, "GR-4-01", "CLA-01", &THREE).await;
    let reply = put(json!({"mode": "errors_first"})).await;
    assert_eq!(
        codes_of(&reply.json(), "topic_codes"),
        ["GR-4-01", "GR-1-01", "GR-2-04", "GR-2-05"]
    );
    // errors_first follows the errors on every read.
    let topics = api.get_as(user, "/api/v1/grammar/topics").await.json();
    assert_eq!(topics["order_mode"], "errors_first");
    assert_eq!(topics["items"][0]["code"], "GR-4-01");
    for (body, field, code) in [
        (
            json!({"mode": "custom", "topic_codes": ["GR-9-99"]}),
            "topic_codes",
            "UNKNOWN_TOPIC",
        ),
        (
            json!({"mode": "custom", "topic_codes": ["GR-1-01", "GR-1-01"]}),
            "topic_codes",
            "DUPLICATE",
        ),
        (
            json!({"mode": "custom", "topic_codes": []}),
            "topic_codes",
            "REQUIRED",
        ),
        (json!({"mode": "custom"}), "topic_codes", "REQUIRED"),
        (json!({"mode": "fast"}), "mode", "INVALID"),
    ] {
        let reply = put(body.clone()).await;
        assert_eq!(reply.status, 422, "{body}");
        assert_eq!(reply.json()["errors"][0]["field"], field);
        assert_eq!(reply.json()["errors"][0]["code"], code);
    }
    let missing = api
        .put_as(user, "/api/v1/grammar/order", &json!({"mode": "map"}), None)
        .await;
    assert_eq!(missing.status, 400);
    // The refused calls left the order as it was.
    assert_eq!(
        api.get_as(user, "/api/v1/grammar/topics").await.json()["order_mode"],
        "errors_first"
    );
}

#[tokio::test]
async fn f08_r02_list_topics_follows_the_order_and_marks_unavailable_topics() {
    let api = Api::new().await;
    standard(&api).await;
    sqlx::query("UPDATE grammar_lessons SET state = 'retired', retired_at = now() WHERE topic_code = 'GR-2-05'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let user = Uuid::now_v7();
    learn(&api, user, "GR-1-01").await;
    let reply = api.get_as(user, "/api/v1/grammar/topics").await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["order_mode"], "map");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), STANDARD.len());
    assert_eq!(items[0]["code"], "GR-1-01");
    assert_eq!(items[0]["mastery"], "learning");
    assert_eq!(items[0]["available"], true);
    assert_eq!(items[0]["next_review_at"], "2027-03-10T17:00:00Z");
    assert_eq!(items[0]["error_codes"], json!(["SVA-01"]));
    assert_eq!(items[0]["prerequisites"], json!([]));
    assert_eq!(items[2]["code"], "GR-2-05");
    assert_eq!(items[2]["available"], false);
    assert_eq!(items[2]["mastery"], "not_started");
    assert_eq!(items[2]["next_review_at"], Value::Null);
    api.put_as(
        user,
        "/api/v1/grammar/order",
        &json!({"mode": "custom", "topic_codes": ["GR-4-01"]}),
        Some(&new_key()),
    )
    .await;
    let body = api.get_as(user, "/api/v1/grammar/topics").await.json();
    assert_eq!(body["items"][0]["code"], "GR-4-01");
    assert_eq!(body["order_mode"], "custom");
    // Another learner has the map order.
    let other = api
        .get_as(Uuid::now_v7(), "/api/v1/grammar/topics")
        .await
        .json();
    assert_eq!(other["items"][0]["code"], "GR-1-01");
}

#[tokio::test]
async fn f08_r02_search_matches_code_title_and_folds_accents_and_escapes_wildcards() {
    let api = Api::new().await;
    catalog(
        &api,
        &[
            ("GR-1-01", &["SVA-01"], "Subject verb agreement"),
            ("GR-2-04", &["ART-01"], "Articles: a, an, the"),
            ("GR-2-05", &["ART-01", "WOR-01"], "Word order"),
        ],
    )
    .await;
    sqlx::query(
        "UPDATE grammar_topics SET title_vi = '\u{110}\u{1ed9}ng t\u{1eeb} khuy\u{1ebf}t thi\u{1ebf}u' WHERE code = 'GR-1-01'",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE grammar_lessons SET state = 'retired', retired_at = now() WHERE topic_code = 'GR-2-05'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let user = Uuid::now_v7();
    let search = |q: &'static str| {
        let (api, user) = (&api, user);
        async move {
            api.get_as(user, &format!("/api/v1/grammar/search?q={q}"))
                .await
        }
    };
    let by_code = search("ART-01").await;
    assert_eq!(by_code.status, 200, "{}", by_code.text());
    let items = by_code.json()["items"].clone();
    let found: Vec<(&str, &str, bool)> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["topic_code"].as_str().unwrap(),
                item["matched"].as_str().unwrap(),
                item["available"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("GR-2-04", "error_code", true),
            ("GR-2-05", "error_code", false)
        ]
    );
    assert_eq!(items[0]["level"], 2);
    assert_eq!(items[0]["title"]["en"], "Articles: a, an, the");
    let accents = search("dong%20tu").await.json();
    assert_eq!(accents["items"][0]["topic_code"], "GR-1-01");
    assert_eq!(accents["items"][0]["matched"], "keyword");
    let lower = search("WORD%20ORDER").await.json();
    assert_eq!(lower["items"][0]["topic_code"], "GR-2-05");
    // A wildcard is a plain character: it finds nothing, not everything.
    for q in ["%25", "_", "%5C"] {
        let body = api
            .get_as(user, &format!("/api/v1/grammar/search?q={q}"))
            .await
            .json();
        assert_eq!(body["items"], json!([]), "{q}");
    }
    let long = format!("/api/v1/grammar/search?q={}", "a".repeat(61));
    for path in [
        long.as_str(),
        "/api/v1/grammar/search?q=",
        "/api/v1/grammar/search?q=%20%20",
        "/api/v1/grammar/search",
    ] {
        let reply = api.get_as(user, path).await;
        assert_eq!(reply.status, 422, "{path}");
        assert_eq!(reply.json()["errors"][0]["field"], "q");
    }
    let ok = format!("/api/v1/grammar/search?q={}", "a".repeat(60));
    assert_eq!(api.get_as(user, &ok).await.status, 200);
}

// ---------------------------------------------------------------------------------------------

/// A learner good at exercises on [`TOPIC`] since [`NOW`], with the clock a day later.
async fn good_learner(api: &Api) -> Uuid {
    let user = Uuid::now_v7();
    learn(api, user, TOPIC).await;
    sqlx::query(
        "UPDATE grammar_mastery SET level = 'good_at_exercises', review_stage = 2, \
         next_review_at = $2, level_changed_at = $3 WHERE user_id = $1",
    )
    .bind(user)
    .bind(at("2027-03-20T17:00:00Z"))
    .bind(at("2027-03-09T03:00:00Z"))
    .execute(&api.db.pool)
    .await
    .unwrap();
    user
}

/// A lesson session with `wrong` wrong answers (error code `SVA-01`), walked to its end.
async fn lesson_with_errors(api: &Api, user: Uuid, wrong: usize) -> Value {
    let session = begin(api, user, "lesson").await;
    for (exercise_id, kind) in exercises(&session).iter().take(wrong) {
        let reply = crate::support::grammar_sessions::answer(
            api,
            user,
            &session,
            exercise_id,
            &crate::support::grammar_sessions::wrong(kind),
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    walk_to_wrap_up(api, user, &session).await;
    let reply = finish(api, user, &session).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

#[tokio::test]
async fn f08_r11_repeated_errors_after_the_level_rose_step_one_level_back_once() {
    let api = Api::new().await;
    crate::support::grammar_sessions::eight(&api).await;
    api.clock.set(at(NOW));
    let user = good_learner(&api).await;
    api.clock.advance(60);
    // Three wrong answers of SVA-01 after the rise: one level back, stage 0, review tomorrow.
    let first = lesson_with_errors(&api, user, 3).await;
    assert_eq!(first["summary"]["mastery_before"], "good_at_exercises");
    assert_eq!(first["summary"]["mastery_after"], "learning");
    let (level, stage, due) = standing(&api, user).await.unwrap();
    assert_eq!((level.as_str(), stage), ("learning", 0));
    assert_eq!(due, Some(at("2027-03-10T17:00:00Z")));
    // Again with no new error since the step back: nothing changes.
    api.clock.advance(60);
    let second = lesson_with_errors(&api, user, 0).await;
    assert_eq!(second["summary"]["mastery_before"], "learning");
    assert_eq!(second["summary"]["mastery_after"], "learning");
}

#[tokio::test]
async fn f08_r11_errors_from_before_the_rise_and_two_errors_leave_the_level_alone() {
    let api = Api::new().await;
    crate::support::grammar_sessions::eight(&api).await;
    api.clock.set(at(NOW));
    // Three errors, but the level rose after them.
    let user = good_learner(&api).await;
    seed_wrongs(
        &api,
        user,
        TOPIC,
        "SVA-01",
        &[
            "2027-03-07T03:00:00Z",
            "2027-03-07T04:00:00Z",
            "2027-03-07T05:00:00Z",
        ],
    )
    .await;
    api.clock.advance(60);
    let done = lesson_with_errors(&api, user, 0).await;
    assert_eq!(done["summary"]["mastery_after"], "good_at_exercises");
    // Two errors after the rise are not enough.
    let two = good_learner(&api).await;
    api.clock.advance(60);
    let done = lesson_with_errors(&api, two, 2).await;
    assert_eq!(done["summary"]["mastery_after"], "good_at_exercises");
    // The rise itself never comes with a step back.
    let (level, _, _) = standing(&api, two).await.unwrap();
    assert_eq!(level, "good_at_exercises");
}

#[tokio::test]
async fn f08_r11_a_topic_that_was_only_learning_is_not_stepped_back_and_usable_is_untouched() {
    let api = Api::new().await;
    crate::support::grammar_sessions::eight(&api).await;
    api.clock.set(at(NOW));
    let user = Uuid::now_v7();
    learn(&api, user, TOPIC).await;
    api.clock.advance(60);
    let done = lesson_with_errors(&api, user, 4).await;
    assert_eq!(done["summary"]["mastery_after"], "learning");
    let (level, stage, _) = standing(&api, user).await.unwrap();
    assert_eq!((level.as_str(), stage), ("learning", 0));
    let started = start_topic(&api, user, TOPIC, "lesson").await;
    assert_eq!(started.status, 201);
}
