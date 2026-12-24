//! Study reminders and content-review notices (F15-R01, R03, R05, R06, R09, R12), driven by a
//! clock that moves only when the test says so. Times are Vietnam time (UTC+7).

#![cfg(test)]

use crate::support;

use common::events::{Outcome, handle_delivery};
use learning::events::contribution::{
    CONTRIBUTION_CONSUMER, CONTRIBUTION_SUBJECT, ContributionHandler,
};
use learning::events::profile::{PROFILE_SUBJECT, ProfileHandler};
use learning::identity::fake::FakeIdentity;
use learning::store::reviews::{self, Item, NewReview};
use learning::vocab::{Game, Memory, Rating};
use serde_json::{Value, json};
use sqlx::Row;
use support::study::{VN, days, studied};
use support::vocab::{insert, new_card};
use support::{Api, context, delivery};
use time::macros::datetime;
use time::{Duration, OffsetDateTime, Time};
use uuid::Uuid;

/// A time of a day of December 2026 in Vietnam.
fn vn(day: u8, hour: u8, minute: u8) -> OffsetDateTime {
    datetime!(2026-12-01 00:00 +7)
        .replace_day(day)
        .unwrap()
        .replace_time(Time::from_hms(hour, minute, 0).unwrap())
}

/// What `identity` answers from now on; `reminder` is `(hour, minute)`.
fn reminder_at(api: &Api, reminder: Option<(u8, u8)>) {
    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.reminder_time = reminder.map(|(hour, minute)| Time::from_hms(hour, minute, 0).unwrap());
    api.identity.answer(profile);
}

/// A learner this service knows: their profile has been read once.
async fn learner(api: &Api) -> Uuid {
    let user = Uuid::now_v7();
    let reply = api.get_as(user, "/api/v1/streak").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    user
}

async fn start(at: OffsetDateTime, reminder: Option<(u8, u8)>) -> (Api, Uuid) {
    let api = Api::new().await;
    api.clock.set(at);
    reminder_at(&api, reminder);
    let user = learner(&api).await;
    (api, user)
}

async fn tick(api: &Api, at: OffsetDateTime) {
    api.clock.set(at);
    learning::notify::tick(&api.state, at).await.unwrap();
}

/// Ten minutes before `at`, six minutes of study.
async fn study_before(api: &Api, user: Uuid, at: OffsetDateTime) {
    let back = api.now();
    api.clock.set(at);
    studied(
        api,
        user,
        at - Duration::minutes(10),
        at - Duration::minutes(4),
    )
    .await;
    api.clock.set(back.max(at));
}

#[derive(Debug, Clone)]
struct Notice {
    id: Uuid,
    group: String,
    kind: String,
    params: Value,
    screen: String,
    target_id: Option<Uuid>,
    delivered_at: Option<OffsetDateTime>,
    cancelled_at: Option<OffsetDateTime>,
    read_at: Option<OffsetDateTime>,
}

async fn notices(api: &Api, user: Uuid) -> Vec<Notice> {
    sqlx::query(
        "SELECT id, group_name, kind, params, screen, target_id, delivered_at, cancelled_at, \
         read_at FROM notifications WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
    .iter()
    .map(|row| Notice {
        id: row.get("id"),
        group: row.get("group_name"),
        kind: row.get("kind"),
        params: row.get("params"),
        screen: row.get("screen"),
        target_id: row.get("target_id"),
        delivered_at: row.get("delivered_at"),
        cancelled_at: row.get("cancelled_at"),
        read_at: row.get("read_at"),
    })
    .collect()
}

async fn delivered(api: &Api, user: Uuid) -> Vec<Notice> {
    notices(api, user)
        .await
        .into_iter()
        .filter(|notice| notice.delivered_at.is_some())
        .collect()
}

async fn events(api: &Api) -> Vec<(Value, Option<Uuid>)> {
    sqlx::query(
        "SELECT payload, user_id FROM outbox_events \
         WHERE subject = 'learning.notification.created.v1'",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
    .iter()
    .map(|row| (row.get("payload"), row.get("user_id")))
    .collect()
}

async fn quiet_hours(api: &Api, user: Uuid, start: (u8, u8), end: (u8, u8)) {
    let time = |(hour, minute)| Time::from_hms(hour, minute, 0).unwrap();
    sqlx::query(
        "INSERT INTO notification_settings (user_id, quiet_start, quiet_end) VALUES ($1, $2, $3)",
    )
    .bind(user)
    .bind(time(start))
    .bind(time(end))
    .execute(&api.db.pool)
    .await
    .unwrap();
}

async fn switch_off(api: &Api, user: Uuid, group: &str) {
    let groups = json!([{"group": group, "channels":
        {"inbox": false, "push": false, "telegram": false, "calendar": false}}]);
    sqlx::query("INSERT INTO notification_settings (user_id, groups) VALUES ($1, $2)")
        .bind(user)
        .bind(groups)
        .execute(&api.db.pool)
        .await
        .unwrap();
}

async fn snooze(api: &Api, user: Uuid, id: Uuid) -> support::Reply {
    api.post_as(
        user,
        &format!("/api/v1/notifications/{id}/snooze"),
        &json!({}),
        Some(&Uuid::now_v7().to_string()),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r03_quiet_hours_move_to_the_morning() {
    let (api, user) = start(vn(15, 10, 0), Some((23, 0))).await;
    for at in [vn(15, 23, 0), vn(15, 23, 30), vn(16, 0, 30), vn(16, 6, 59)] {
        tick(&api, at).await;
        assert!(delivered(&api, user).await.is_empty(), "{at}");
    }
    tick(&api, vn(16, 7, 0)).await;
    let sent = delivered(&api, user).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].delivered_at, Some(vn(16, 7, 0)));
    assert_eq!(events(&api).await.len(), 1);

    // The service was down at 21:30 and runs again inside the quiet hours.
    let (api, user) = start(vn(15, 10, 0), Some((21, 30))).await;
    tick(&api, vn(15, 22, 30)).await;
    assert!(delivered(&api, user).await.is_empty());
    tick(&api, vn(16, 7, 0)).await;
    assert_eq!(delivered(&api, user).await.len(), 1);

    let (api, user) = start(vn(15, 10, 0), Some((12, 30))).await;
    quiet_hours(&api, user, (12, 0), (13, 0)).await;
    tick(&api, vn(15, 12, 30)).await;
    assert!(delivered(&api, user).await.is_empty());
    tick(&api, vn(15, 13, 0)).await;
    assert_eq!(delivered(&api, user).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_a_slot_long_past_is_skipped() {
    let (api, user) = start(vn(15, 7, 0), Some((8, 0))).await;
    tick(&api, vn(15, 10, 1)).await;
    assert!(notices(&api, user).await.is_empty());
    tick(&api, vn(16, 10, 0)).await;
    assert_eq!(
        delivered(&api, user).await.len(),
        1,
        "two hours is still sent"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r12_a_reminder_names_one_job() {
    let (api, user) = start(vn(15, 10, 0), None).await;
    tick(&api, vn(15, 19, 59)).await;
    assert!(notices(&api, user).await.is_empty());
    tick(&api, vn(15, 20, 0)).await;
    let sent = delivered(&api, user).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        (sent[0].group.as_str(), sent[0].kind.as_str()),
        ("study", "STUDY_REMINDER")
    );
    assert_eq!(sent[0].screen, "daily_session");
    assert_eq!(sent[0].params, json!({"minutes": 20}));
    assert_eq!(
        events(&api).await,
        [(
            json!({"notification_id": sent[0].id, "group": "study"}),
            Some(user)
        )]
    );

    let (api, user) = start(vn(15, 10, 0), None).await;
    let card = new_card(user, "alpha");
    let card_id = card.id;
    insert(&api.db.pool, &card).await;
    let learnt = api.now() - Duration::days(10);
    let review = Item::Review(NewReview {
        op_id: Uuid::now_v7(),
        card_id,
        memory: Memory::Read,
        game: Game::Flashcard,
        rating: Rating::Good,
        elapsed_ms: 1000,
        reviewed_at: learnt,
    });
    let mut tx = api.db.pool.begin().await.unwrap();
    reviews::record(&mut tx, user, &[review], api.now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    tick(&api, vn(15, 20, 0)).await;
    let sent = delivered(&api, user).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].kind, "REVIEW_DUE");
    assert_eq!(sent[0].screen, "vocab_review");
    // One per word and kind of memory, as the review queue counts them.
    assert_eq!(sent[0].params, json!({"count": 2, "minutes": 1}));
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_a_streak_at_risk_is_told_at_half_past_nine() {
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    study_before(&api, user, vn(14, 12, 0)).await;
    tick(&api, vn(15, 20, 0)).await;
    tick(&api, vn(15, 21, 29)).await;
    assert_eq!(delivered(&api, user).await.len(), 1);
    tick(&api, vn(15, 21, 30)).await;
    let sent = delivered(&api, user).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1].kind, "STREAK_AT_RISK");
    assert_eq!(sent[1].params, json!({"count": 1, "minutes": 5}));
    assert_eq!(sent[1].screen, "daily_session");

    // The service was down until the night: it is too late to say the streak is at risk.
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    study_before(&api, user, vn(14, 12, 0)).await;
    tick(&api, vn(15, 22, 30)).await;
    assert!(notices(&api, user).await.is_empty());

    // No second reminder for a late first one, or when 21:30 is a quiet time.
    let (api, user) = start(vn(15, 10, 0), Some((21, 0))).await;
    study_before(&api, user, vn(14, 12, 0)).await;
    tick(&api, vn(15, 21, 0)).await;
    tick(&api, vn(15, 21, 30)).await;
    assert_eq!(notices(&api, user).await.len(), 1);

    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    quiet_hours(&api, user, (21, 0), (7, 0)).await;
    study_before(&api, user, vn(14, 12, 0)).await;
    tick(&api, vn(15, 20, 0)).await;
    tick(&api, vn(15, 21, 30)).await;
    assert_eq!(notices(&api, user).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r03_at_most_two_study_notices_a_day() {
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    study_before(&api, user, vn(14, 12, 0)).await;
    tick(&api, vn(15, 20, 0)).await;
    let first = delivered(&api, user).await[0].id;
    let reply = snooze(&api, user, first).await;
    assert_eq!(reply.status, 204, "{}", reply.text());
    tick(&api, vn(15, 20, 29)).await;
    assert_eq!(delivered(&api, user).await.len(), 1);
    tick(&api, vn(15, 20, 30)).await;
    assert_eq!(delivered(&api, user).await.len(), 2);
    tick(&api, vn(15, 21, 30)).await;
    let all = notices(&api, user).await;
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[2].kind, "STREAK_AT_RISK");
    assert!(all[2].cancelled_at.is_some() && all[2].delivered_at.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_studied_five_minutes_cancels_reminders() {
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    study_before(&api, user, vn(15, 19, 0)).await;
    tick(&api, vn(15, 20, 0)).await;
    tick(&api, vn(15, 21, 30)).await;
    assert!(delivered(&api, user).await.is_empty());
    assert!(events(&api).await.is_empty());

    // Planned at 23:00, held for the night, studied before it went out.
    let (api, user) = start(vn(15, 10, 0), Some((23, 0))).await;
    tick(&api, vn(15, 23, 0)).await;
    let early = vn(16, 6, 30);
    api.clock.set(early);
    studied(
        &api,
        user,
        early - Duration::minutes(10),
        early - Duration::minutes(6),
    )
    .await;
    assert!(notices(&api, user).await[0].cancelled_at.is_none(), "4 min");
    studied(
        &api,
        user,
        early - Duration::minutes(6),
        early - Duration::minutes(5),
    )
    .await;
    assert_eq!(days(&api, user).await[0].seconds, 300);
    assert_eq!(notices(&api, user).await[0].cancelled_at, Some(early));
    tick(&api, vn(16, 7, 0)).await;
    assert!(delivered(&api, user).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_a_late_reminder_of_a_studied_day_is_never_sent() {
    // Studied after the reminder was planned and held for the night.
    let (api, user) = start(vn(15, 10, 0), Some((23, 0))).await;
    tick(&api, vn(15, 23, 0)).await;
    let waiting = notices(&api, user).await;
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert!(waiting[0].cancelled_at.is_none());
    study_before(&api, user, vn(15, 23, 20)).await;
    assert_eq!(
        notices(&api, user).await[0].cancelled_at,
        Some(vn(15, 23, 20))
    );
    tick(&api, vn(16, 7, 0)).await;
    assert!(delivered(&api, user).await.is_empty());

    // Studied before the time of the reminder.
    let (api, user) = start(vn(15, 10, 0), Some((23, 0))).await;
    study_before(&api, user, vn(15, 20, 0)).await;
    tick(&api, vn(15, 23, 0)).await;
    assert!(notices(&api, user).await.is_empty());
    tick(&api, vn(16, 7, 0)).await;
    assert!(notices(&api, user).await.is_empty());

    // The next day is a new one.
    tick(&api, vn(16, 23, 0)).await;
    tick(&api, vn(17, 7, 0)).await;
    assert_eq!(delivered(&api, user).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r12_a_streak_warning_snoozed_into_the_night_is_dropped() {
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    study_before(&api, user, vn(14, 12, 0)).await;
    tick(&api, vn(15, 20, 0)).await;
    tick(&api, vn(15, 21, 30)).await;
    let warning = delivered(&api, user).await.pop().unwrap();
    assert_eq!(warning.kind, "STREAK_AT_RISK");
    api.clock.set(vn(15, 21, 45));
    assert_eq!(snooze(&api, user, warning.id).await.status, 204);
    tick(&api, vn(15, 22, 15)).await;
    tick(&api, vn(16, 7, 0)).await;
    let all = notices(&api, user).await;
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[2].kind, "STREAK_AT_RISK");
    assert_eq!(all[2].cancelled_at, Some(vn(15, 22, 15)));
    assert_eq!(delivered(&api, user).await.len(), 2);
}

/// Ticks at 20:00 of each day; the kinds delivered on that day.
async fn evenings(api: &Api, user: Uuid, days: std::ops::RangeInclusive<u8>) -> Vec<(u8, String)> {
    let mut seen = delivered(api, user).await.len();
    let mut found = Vec::new();
    for day in days {
        tick(api, vn(day, 20, 0)).await;
        let sent = delivered(api, user).await;
        found.extend(sent[seen..].iter().map(|n| (day, n.kind.clone())));
        seen = sent.len();
    }
    found
}

fn reminders(days: &[u8]) -> Vec<(u8, String)> {
    days.iter()
        .map(|day| (*day, "STUDY_REMINDER".to_owned()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r05_unopened_for_seven_days_reduces() {
    let (api, user) = start(vn(1, 9, 0), Some((20, 0))).await;
    study_before(&api, user, vn(1, 12, 0)).await;
    assert_eq!(
        evenings(&api, user, 2..=14).await,
        reminders(&[2, 3, 4, 5, 6, 7, 8, 10, 12, 14])
    );

    // Opening one brings the daily reminder back.
    let last = delivered(&api, user).await.pop().unwrap();
    api.clock.set(vn(14, 20, 1));
    assert_eq!(snooze(&api, user, last.id).await.status, 204);
    tick(&api, vn(14, 20, 31)).await;
    sqlx::query("UPDATE notifications SET read_at = $1 WHERE read_at IS NULL")
        .bind(vn(14, 21, 0))
        .execute(&api.db.pool)
        .await
        .unwrap();
    study_before(&api, user, vn(14, 22, 0)).await;
    assert_eq!(
        evenings(&api, user, 15..=17).await,
        reminders(&[15, 16, 17])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r05_fourteen_idle_days_one_comeback_then_silence() {
    let (api, user) = start(vn(1, 9, 0), Some((20, 0))).await;
    study_before(&api, user, vn(1, 12, 0)).await;
    evenings(&api, user, 2..=14).await;
    assert_eq!(
        evenings(&api, user, 15..=20).await,
        [(15, "COMEBACK".to_owned())]
    );
    let comeback = delivered(&api, user).await.pop().unwrap();
    assert_eq!(comeback.screen, "daily_session");

    study_before(&api, user, vn(21, 12, 0)).await;
    assert_eq!(
        evenings(&api, user, 22..=24).await,
        reminders(&[22, 23, 24])
    );

    // Never studied: counted from the day the learner was first seen.
    let (api, user) = start(vn(1, 9, 0), Some((20, 0))).await;
    evenings(&api, user, 1..=14).await;
    assert_eq!(
        evenings(&api, user, 15..=17).await,
        [(15, "COMEBACK".to_owned())]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r03_a_group_switched_off_creates_nothing() {
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    switch_off(&api, user, "study").await;
    tick(&api, vn(15, 20, 0)).await;
    assert!(notices(&api, user).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_two_ticks_at_once_send_once() {
    let (api, first) = start(vn(15, 10, 0), Some((20, 0))).await;
    let mut users = vec![first];
    for _ in 0..4 {
        users.push(learner(&api).await);
    }
    let now = vn(15, 20, 0);
    api.clock.set(now);
    let (a, b) = tokio::join!(
        learning::notify::tick(&api.state, now),
        learning::notify::tick(&api.state, now),
    );
    a.unwrap();
    b.unwrap();
    for user in &users {
        assert_eq!(delivered(&api, *user).await.len(), 1);
        assert_eq!(notices(&api, *user).await.len(), 1);
    }
    assert_eq!(events(&api).await.len(), users.len());

    // Rows that wait already when both instances look: the sending itself overlaps.
    for user in &users {
        for _ in 0..5 {
            assert!(reviewed(&api, Uuid::now_v7(), *user, *user, Uuid::now_v7()).await);
        }
    }
    let (a, b) = tokio::join!(
        learning::notify::tick(&api.state, now),
        learning::notify::tick(&api.state, now),
    );
    assert_eq!(a.unwrap().delivered + b.unwrap().delivered, users.len() * 5);
    assert_eq!(events(&api).await.len(), users.len() * 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r01_a_changed_reminder_time_is_planned_again() {
    let (api, user) = start(vn(15, 10, 0), Some((20, 0))).await;
    tick(&api, vn(15, 10, 0)).await;
    reminder_at(&api, Some((10, 30)));
    let message = delivery(
        PROFILE_SUBJECT,
        Uuid::now_v7(),
        Some(user),
        &json!({"user_id": user, "version": 2, "changed_fields": ["settings.reminder_time"]}),
    );
    let outcome = handle_delivery(
        &api.db.pool,
        "learning-profile",
        &message,
        &ProfileHandler,
        &context(),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Outcome::Processed);
    tick(&api, vn(15, 10, 6)).await;
    assert!(notices(&api, user).await.is_empty());
    tick(&api, vn(15, 10, 30)).await;
    assert_eq!(delivered(&api, user).await.len(), 1);
}

async fn reviewed(api: &Api, event: Uuid, header: Uuid, contributor: Uuid, target: Uuid) -> bool {
    let payload = json!({
        "contribution_id": Uuid::now_v7(), "contributor_id": contributor,
        "target_type": "test", "target_id": target, "decision": "return",
    });
    let message = delivery(CONTRIBUTION_SUBJECT, event, Some(header), &payload);
    let handler = ContributionHandler::new(api.state.clock.clone(), api.state.ids.clone());
    handle_delivery(
        &api.db.pool,
        CONTRIBUTION_CONSUMER,
        &message,
        &handler,
        &context(),
    )
    .await
    .is_ok_and(|outcome| outcome == Outcome::Processed)
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r03_content_review_notifies_once() {
    let api = Api::new().await;
    reminder_at(&api, Some((20, 0)));
    api.clock.set(vn(15, 23, 0));
    let user = Uuid::now_v7();
    let target = Uuid::now_v7();
    let event = Uuid::now_v7();
    assert!(reviewed(&api, event, user, user, target).await);
    assert!(!reviewed(&api, event, user, user, target).await);
    assert!(!reviewed(&api, Uuid::now_v7(), Uuid::now_v7(), user, target).await);
    assert_eq!(notices(&api, user).await.len(), 1);

    tick(&api, vn(15, 23, 0)).await;
    assert!(delivered(&api, user).await.is_empty(), "quiet hours apply");
    tick(&api, vn(16, 7, 0)).await;
    let sent = delivered(&api, user).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        (sent[0].group.as_str(), sent[0].kind.as_str()),
        ("content", "CONTENT_REVIEWED")
    );
    assert_eq!(sent[0].screen, "test");
    assert_eq!(sent[0].target_id, Some(target));
    assert_eq!(sent[0].params, json!({"decision": "return"}));

    let quiet = Uuid::now_v7();
    switch_off(&api, quiet, "content").await;
    assert!(reviewed(&api, Uuid::now_v7(), quiet, quiet, target).await);
    assert!(notices(&api, quiet).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn f15_r12_snooze_only_own_delivered() {
    let (api, a) = start(vn(15, 10, 0), Some((20, 0))).await;
    let b = learner(&api).await;
    tick(&api, vn(15, 20, 0)).await;
    let mine = delivered(&api, a).await[0].id;

    assert_eq!(snooze(&api, b, mine).await.status, 404);
    assert_eq!(snooze(&api, a, Uuid::now_v7()).await.status, 404);
    let bad = api
        .post_as(
            a,
            "/api/v1/notifications/nope/snooze",
            &json!({}),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(bad.status, 404);
    let no_key = api
        .post_as(
            a,
            &format!("/api/v1/notifications/{mine}/snooze"),
            &json!({}),
            None,
        )
        .await;
    assert_eq!(no_key.status, 400);
    assert_eq!(notices(&api, a).await.len(), 1);
    assert!(notices(&api, a).await[0].read_at.is_none());

    assert_eq!(snooze(&api, a, mine).await.status, 204);
    assert_eq!(snooze(&api, a, mine).await.status, 204);
    let all = notices(&api, a).await;
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(all[0].read_at, Some(vn(15, 20, 0)));
    assert_eq!(all[1].kind, all[0].kind);
    assert_eq!(snooze(&api, a, all[1].id).await.status, 404, "not sent yet");
}
