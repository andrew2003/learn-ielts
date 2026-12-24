//! `GET /api/v1/streak` and the bonus for the daily goal (F15-R01, F15-R06).

#![cfg(test)]

use crate::support;

use serde_json::json;
use support::study::{VN, api_in, pairs, post_spans, span, states, streak, studied, zone};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// 19:00 of 15 December in Vietnam.
const NOW: OffsetDateTime = datetime!(2026-12-15 12:00 UTC);

/// 10:00 in Vietnam on a day of December.
fn morning(day: u8) -> OffsetDateTime {
    datetime!(2026-12-01 03:00 UTC).replace_day(day).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_no_study_is_no_streak() {
    let api = api_in(VN, NOW).await;
    let answer = streak(&api, Uuid::now_v7()).await;
    assert_eq!(
        answer,
        json!({
            "current": 0, "longest": 0,
            "today": {"minutes": 0, "counted": false, "goal_minutes": 20, "goal_met": false},
            "protects_left": 2, "makeup": null,
            "days": [{"date": "2026-12-15", "state": "today"}],
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r06_late_sync_restores_the_streak() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    for day in [11, 12] {
        studied(
            &api,
            user,
            morning(day),
            morning(day) + Duration::minutes(6),
        )
        .await;
    }
    studied(&api, user, morning(15), morning(15) + Duration::minutes(6)).await;
    let answer = streak(&api, user).await;
    assert_eq!(
        (&answer["current"], &answer["longest"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(
        states(&answer),
        pairs(&[
            ("2026-12-11", "studied"),
            ("2026-12-12", "studied"),
            ("2026-12-13", "missed"),
            ("2026-12-14", "missed"),
            ("2026-12-15", "studied"),
        ])
    );

    // The phone was offline on 13 and 14 December and sends them now.
    let late: Vec<_> = [13, 14]
        .map(|day| span(morning(day), morning(day) + Duration::minutes(6)))
        .into();
    post_spans(&api, user, &late).await;
    let answer = streak(&api, user).await;
    assert_eq!(
        (&answer["current"], &answer["longest"]),
        (&json!(5), &json!(5))
    );
    assert!(states(&answer).iter().all(|(_, state)| state == "studied"));
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_five_minutes_count_four_do_not() {
    let api = api_in(VN, NOW).await;
    let short = Uuid::now_v7();
    studied(
        &api,
        short,
        morning(15),
        morning(15) + Duration::seconds(299),
    )
    .await;
    let answer = streak(&api, short).await;
    assert_eq!(answer["current"], 0, "{answer}");
    assert_eq!(answer["today"]["counted"], false);
    assert_eq!(answer["today"]["minutes"], 4);
    assert_eq!(states(&answer), pairs(&[("2026-12-15", "today")]));

    let enough = Uuid::now_v7();
    studied(
        &api,
        enough,
        morning(15),
        morning(15) + Duration::seconds(300),
    )
    .await;
    let answer = streak(&api, enough).await;
    assert_eq!(answer["current"], 1, "{answer}");
    assert_eq!(answer["today"]["counted"], true);
    assert_eq!(answer["today"]["minutes"], 5);
    assert_eq!(states(&answer), pairs(&[("2026-12-15", "studied")]));
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_a_streak_from_yesterday_is_still_running() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    studied(&api, user, morning(13), morning(13) + Duration::minutes(6)).await;
    studied(&api, user, morning(14), morning(14) + Duration::minutes(6)).await;
    let answer = streak(&api, user).await;
    assert_eq!(answer["current"], 2, "{answer}");
    assert_eq!(
        states(&answer).last(),
        pairs(&[("2026-12-15", "today")]).last()
    );
    api.clock.set(NOW + Duration::days(1));
    let answer = streak(&api, user).await;
    assert_eq!(
        (&answer["current"], &answer["longest"]),
        (&json!(0), &json!(2))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_goal_bonus_once() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    let bonuses = || async {
        api.db
            .count("SELECT count(*) FROM point_entries WHERE code = 'DAILY_GOAL' AND points = 10")
            .await
    };
    studied(&api, user, morning(15), morning(15) + Duration::minutes(19)).await;
    let answer = streak(&api, user).await;
    assert_eq!(answer["today"]["goal_met"], false, "{answer}");
    assert_eq!(bonuses().await, 0);

    let item = span(
        morning(15) + Duration::minutes(30),
        morning(15) + Duration::minutes(31),
    );
    post_spans(&api, user, std::slice::from_ref(&item)).await;
    let answer = streak(&api, user).await;
    assert_eq!(answer["today"]["goal_minutes"], 20);
    assert_eq!(answer["today"]["goal_met"], true, "{answer}");
    assert_eq!(bonuses().await, 1);

    post_spans(&api, user, std::slice::from_ref(&item)).await;
    studied(
        &api,
        user,
        morning(15) + Duration::minutes(40),
        morning(15) + Duration::minutes(50),
    )
    .await;
    assert_eq!(bonuses().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_todays_goal_follows_the_plan_until_it_is_met() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    studied(&api, user, morning(14), morning(14) + Duration::minutes(10)).await;
    studied(&api, user, morning(15), morning(15) + Duration::minutes(12)).await;
    let saved = api
        .put_as(
            user,
            "/api/v1/study-plan",
            &json!({"sessions_per_week": 5, "minutes": 10}),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let answer = streak(&api, user).await;
    assert_eq!(answer["today"]["goal_minutes"], 10, "{answer}");
    assert_eq!(answer["today"]["goal_met"], true, "{answer}");
    let past: i16 = sqlx::query_scalar(
        "SELECT goal_minutes FROM study_days WHERE user_id = $1 AND day = '2026-12-14'",
    )
    .bind(user)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(past, 20, "a past day keeps its goal");

    let saved = api
        .put_as(
            user,
            "/api/v1/study-plan",
            &json!({"sessions_per_week": 5, "minutes": 60}),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    let answer = streak(&api, user).await;
    assert_eq!(
        answer["today"]["goal_minutes"], 10,
        "met goals stay: {answer}"
    );
    assert_eq!(answer["today"]["goal_met"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r06_a_short_day_after_a_zone_jump_is_not_missed() {
    // 20:00 of 13 December in Honolulu; the next study is on 15 December in Auckland.
    let first = datetime!(2026-12-14 06:00 UTC);
    let end = first + Duration::minutes(6);
    for (next, current, listed) in [
        (
            end + Duration::hours(14),
            2,
            &[("2026-12-13", "studied"), ("2026-12-15", "studied")][..],
        ),
        (
            end + Duration::hours(24),
            2,
            &[("2026-12-13", "studied"), ("2026-12-15", "studied")][..],
        ),
        (
            end + Duration::hours(25),
            1,
            &[
                ("2026-12-13", "studied"),
                ("2026-12-14", "missed"),
                ("2026-12-15", "studied"),
            ][..],
        ),
    ] {
        let api = api_in("Pacific/Honolulu", first + Duration::hours(1)).await;
        let user = Uuid::now_v7();
        studied(&api, user, first, end).await;
        zone(&api, "Pacific/Auckland");
        api.clock.set(next + Duration::minutes(10));
        studied(&api, user, next, next + Duration::minutes(6)).await;
        let answer = streak(&api, user).await;
        assert_eq!(answer["current"], current, "{answer}");
        assert_eq!(states(&answer), pairs(listed), "{answer}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_streak_is_per_user() {
    let api = api_in(VN, NOW).await;
    let a = Uuid::now_v7();
    let b = Uuid::now_v7();
    studied(&api, a, morning(15), morning(15) + Duration::minutes(30)).await;
    let answer = streak(&api, b).await;
    assert_eq!(
        (&answer["current"], &answer["longest"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(answer["today"]["minutes"], 0);
    assert_eq!(states(&answer), pairs(&[("2026-12-15", "today")]));
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_the_list_of_days_stops_after_six_weeks() {
    let api = api_in(VN, datetime!(2026-11-01 12:00 UTC)).await;
    let user = Uuid::now_v7();
    let first = datetime!(2026-11-01 03:00 UTC);
    studied(&api, user, first, first + Duration::minutes(6)).await;
    api.clock.set(NOW);
    let answer = streak(&api, user).await;
    let listed = states(&answer);
    assert_eq!(listed.len(), 42);
    assert_eq!(listed[0].0, "2026-11-04");
    assert_eq!(answer["longest"], 1);
}
