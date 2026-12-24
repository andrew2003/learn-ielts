//! Study days: the spans of a learner added up per calendar day of their zone (F12-R02,
//! F12-R07, F13-R10).

#![cfg(test)]

use crate::support;

use support::study::{
    VN, api_in, days, post_spans, seconds_by_day, span, states, streak, studied, zone,
};
use time::macros::{date, datetime};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// 19:00 of 15 December in Vietnam.
const NOW: OffsetDateTime = datetime!(2026-12-15 12:00 UTC);

#[tokio::test(flavor = "multi_thread")]
async fn f12_r07_two_devices_count_once() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    let t = |minutes: i64| datetime!(2026-12-15 03:00 UTC) + Duration::minutes(minutes);
    studied(&api, user, t(0), t(20)).await;
    studied(&api, user, t(10), t(30)).await;
    assert_eq!(
        seconds_by_day(&api, user).await,
        [(date!(2026 - 12 - 15), 1800)]
    );

    // Sent at the same moment: the second batch must see the first.
    let other = Uuid::now_v7();
    let phone = [span(t(0), t(20))];
    let laptop = [span(t(10), t(30))];
    let tablet = [span(t(25), t(40))];
    tokio::join!(
        post_spans(&api, other, &phone),
        post_spans(&api, other, &laptop),
        post_spans(&api, other, &tablet),
    );
    assert_eq!(
        seconds_by_day(&api, other).await,
        [(date!(2026 - 12 - 15), 2400)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f13_r10_a_zone_change_loses_no_day() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    for day in [13, 14, 15] {
        // 09:00 in Vietnam.
        let from = datetime!(2026-12-01 02:00 UTC).replace_day(day).unwrap();
        studied(&api, user, from, from + Duration::minutes(10)).await;
    }
    let before = days(&api, user).await;
    assert_eq!(before.len(), 3);

    zone(&api, "America/New_York");
    api.clock.set(datetime!(2026-12-16 18:00 UTC));
    // 20:00 of 15 December in New York is already 16 December in Vietnam.
    let evening = datetime!(2026-12-16 01:00 UTC);
    studied(&api, user, evening, evening + Duration::minutes(10)).await;
    studied(
        &api,
        user,
        datetime!(2026-12-16 17:00 UTC),
        datetime!(2026-12-16 17:10 UTC),
    )
    .await;

    let after = days(&api, user).await;
    assert_eq!(after[..2], before[..2], "old days did not move");
    assert_eq!(
        after
            .iter()
            .map(|row| (row.day, row.seconds))
            .collect::<Vec<_>>(),
        [
            (date!(2026 - 12 - 13), 600),
            (date!(2026 - 12 - 14), 600),
            (date!(2026 - 12 - 15), 1200),
            (date!(2026 - 12 - 16), 600),
        ]
    );
    let answer = streak(&api, user).await;
    assert_eq!(answer["current"], 4, "{answer}");
    assert!(states(&answer).iter().all(|(_, state)| state == "studied"));
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r07_a_span_over_midnight_is_split() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    // 23:50 to 00:10 in Vietnam.
    studied(
        &api,
        user,
        datetime!(2026-12-13 16:50 UTC),
        datetime!(2026-12-13 17:10 UTC),
    )
    .await;
    assert_eq!(
        seconds_by_day(&api, user).await,
        [(date!(2026 - 12 - 13), 600), (date!(2026 - 12 - 14), 600)]
    );

    // Summer time ends in New York on 1 November 2026: that day has 25 hours.
    let api = api_in("America/New_York", datetime!(2026-11-03 12:00 UTC)).await;
    let user = Uuid::now_v7();
    studied(
        &api,
        user,
        datetime!(2026-11-01 03:50 UTC),
        datetime!(2026-11-01 04:10 UTC),
    )
    .await;
    studied(
        &api,
        user,
        datetime!(2026-11-02 04:50 UTC),
        datetime!(2026-11-02 05:10 UTC),
    )
    .await;
    assert_eq!(
        seconds_by_day(&api, user).await,
        [
            (date!(2026 - 10 - 31), 600),
            (date!(2026 - 11 - 01), 1200),
            (date!(2026 - 11 - 02), 600),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_recompute_gives_the_same_rows() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    let base = datetime!(2026-12-10 03:00 UTC);
    let spans: Vec<(i64, i64)> = vec![
        (0, 7),
        (5, 12),
        (30, 40),
        (24 * 60 - 10, 24 * 60 + 5),
        (24 * 60, 24 * 60 + 3),
        (2 * 24 * 60 + 100, 2 * 24 * 60 + 110),
        (14 * 60 - 20, 14 * 60 + 20),
        (2, 3),
    ];
    let item =
        |(from, to): (i64, i64)| span(base + Duration::minutes(from), base + Duration::minutes(to));
    for pair in &spans {
        post_spans(&api, user, &[item(*pair)]).await;
    }
    for index in [6, 2, 7, 0, 4, 5, 1, 3] {
        post_spans(&api, other, &[item(spans[index])]).await;
    }
    let rows = days(&api, user).await;
    assert!(rows.len() >= 3, "{rows:?}");
    assert_eq!(rows, days(&api, other).await, "the order does not matter");

    sqlx::query(
        "UPDATE study_days SET seconds = 0, first_at = $2, last_at = $2, goal_minutes = 77, \
         goal_met_at = $2 WHERE user_id = $1",
    )
    .bind(user)
    .bind(NOW)
    .execute(&api.db.pool)
    .await
    .unwrap();
    learning::study::recompute_all(&api.state, user)
        .await
        .unwrap();
    assert_eq!(days(&api, user).await, rows);
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM study_days WHERE user_id = $1 AND goal_minutes = 77 \
         AND goal_met_at = $2",
    )
    .bind(user)
    .bind(NOW)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(kept, i64::try_from(rows.len()).unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r07_spans_stored_without_a_zone_are_counted_in_the_learners_zone() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO activity_intervals (user_id, op_id, device, kind, from_at, to_at, created_at) \
         VALUES ($1, $2, 'phone', 'dictation', $3, $4, $4)",
    )
    .bind(user)
    .bind(Uuid::now_v7())
    .bind(datetime!(2026-12-14 17:00 UTC))
    .bind(datetime!(2026-12-14 17:08 UTC))
    .execute(&api.db.pool)
    .await
    .unwrap();
    let answer = streak(&api, user).await;
    assert_eq!(answer["today"]["minutes"], 8, "{answer}");
    assert_eq!(
        seconds_by_day(&api, user).await,
        [(date!(2026 - 12 - 15), 480)]
    );
    let tz: Option<String> = sqlx::query_scalar("SELECT tz FROM activity_intervals")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(tz.as_deref(), Some(VN));
}

#[tokio::test(flavor = "multi_thread")]
async fn f12_r02_a_batch_with_nothing_new_changes_no_day() {
    let api = api_in(VN, NOW).await;
    let user = Uuid::now_v7();
    let item = span(NOW - Duration::minutes(30), NOW - Duration::minutes(20));
    post_spans(&api, user, std::slice::from_ref(&item)).await;
    let before: OffsetDateTime = sqlx::query_scalar("SELECT updated_at FROM study_days")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    api.clock.advance(60);
    let again = post_spans(&api, user, std::slice::from_ref(&item))
        .await
        .json();
    assert_eq!(again["duplicates"].as_array().unwrap().len(), 1);
    let after: OffsetDateTime = sqlx::query_scalar("SELECT updated_at FROM study_days")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(before, after);
}
