//! Study reminders and notices. One [`tick`] looks at the learners whose time has come, plans
//! their notices and sends what is due: a row is marked delivered and announced by event in one
//! transaction. Kinds, counts and params are never logged.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use common::events::NewEvent;
use serde_json::json;
use sqlx::PgConnection;
use time::{Date, Duration, OffsetDateTime, Time};
use uuid::Uuid;

use crate::api::daily::due_words;
use crate::api::error::ApiResult;
use crate::api::errors::store_error;
use crate::app::AppState;
use crate::identity::profile::{self, LearnerProfile};
use crate::store::notifications::{self as store, New, Settings};
use crate::store::{daily, study_days, zone};
use crate::study::{self, COUNTED_SECONDS, Learner};
use crate::vocab::queue::REVIEW_SECONDS;

pub mod rules;

use rules::{Choice, Due, Facts, Quiet, Slot, Verdict};

pub const TICK_EVERY: StdDuration = StdDuration::from_secs(60);
/// Most learners (planning, delivery) and most rows of one learner handled in a tick.
pub const BATCH: i64 = 200;
/// How long a claimed learner is left to the instance that claimed them.
const LEASE: Duration = Duration::minutes(5);
pub const CREATED_EVENT: &str = "learning.notification.created.v1";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub planned: usize,
    pub delivered: usize,
    pub cancelled: usize,
    pub failed: usize,
}

pub async fn tick(state: &AppState, now: OffsetDateTime) -> ApiResult<Report> {
    let micros = now.nanosecond() / 1000 * 1000;
    let now = now.replace_nanosecond(micros).unwrap_or(now);
    let mut report = Report::default();
    plan_due(state, now, &mut report).await?;
    deliver_due(state, now, &mut report).await?;
    Ok(report)
}

pub fn spawn(state: Arc<AppState>, every: StdDuration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match tick(&state, state.clock.now()).await {
                Ok(report) if report == Report::default() => {}
                Ok(report) => tracing::info!(
                    planned = report.planned,
                    delivered = report.delivered,
                    cancelled = report.cancelled,
                    failed = report.failed,
                    "notifications ticked"
                ),
                Err(error) => tracing::warn!(status = error.status(), "notification tick failed"),
            }
            tokio::time::sleep(every).await;
        }
    })
}

/// Once today counts, every reminder still waiting is dropped, also one held until the morning:
/// none is planned ahead of its day. Runs in the transaction that stored the study.
pub async fn cancel_if_studied(
    conn: &mut PgConnection,
    user_id: Uuid,
    learner: &Learner,
    now: OffsetDateTime,
) -> ApiResult<()> {
    if !counted_on(conn, user_id, learner.today).await? {
        return Ok(());
    }
    store::cancel_waiting_study(conn, user_id, now)
        .await
        .map_err(store_error)
}

async fn plan_due(state: &AppState, now: OffsetDateTime, report: &mut Report) -> ApiResult<()> {
    let lease = now + LEASE;
    let mut tx = state.pool.begin().await?;
    store::seed_schedule(&mut tx, now, BATCH)
        .await
        .map_err(store_error)?;
    let claimed = store::claim_due(&mut tx, now, lease, BATCH)
        .await
        .map_err(store_error)?;
    tx.commit().await?;
    for (user_id, first_seen) in claimed {
        // A learner that fails is looked at again when the lease runs out.
        match plan_user(state, user_id, first_seen, now).await {
            Ok((planned, next)) => {
                let mut conn = state.pool.acquire().await?;
                store::set_next_check(&mut conn, user_id, lease, next)
                    .await
                    .map_err(store_error)?;
                report.planned += planned;
            }
            Err(error) => {
                tracing::warn!(status = error.status(), "cannot plan notifications");
                report.failed += 1;
            }
        }
    }
    Ok(())
}

/// Plans the slots of the learner that have come, and answers when the next one is.
async fn plan_user(
    state: &AppState,
    user_id: Uuid,
    first_seen: OffsetDateTime,
    now: OffsetDateTime,
) -> ApiResult<(usize, OffsetDateTime)> {
    let profile = profile::for_user(state, user_id, now).await;
    let learner = study::up_to_date(state, user_id, &profile, now).await?;
    let mut conn = state.pool.acquire().await?;
    let reminder = profile.reminder_time.unwrap_or(rules::DEFAULT_REMINDER);
    let mut planned = 0;
    // Always replaced: the reminder of tomorrow is ahead of now.
    let mut next = now + Duration::days(1);
    let days = [
        learner.today.previous_day(),
        Some(learner.today),
        learner.today.next_day(),
    ];
    for date in days.into_iter().flatten() {
        for (slot, time) in rules::slots(reminder) {
            let at = zone::instant(&mut conn, date, time, &profile.tz)
                .await
                .map_err(store_error)?;
            if at > now {
                next = next.min(at);
            } else if now - at <= rules::LATE_AT_MOST {
                let found = Slotted {
                    user_id,
                    slot,
                    date,
                    time,
                    first_seen,
                    goal_minutes: learner.goal_minutes,
                };
                if plan_slot(state, &mut conn, &profile, &found, now).await? {
                    planned += 1;
                }
            }
        }
    }
    Ok((planned, next))
}

struct Slotted {
    user_id: Uuid,
    slot: Slot,
    date: Date,
    time: Time,
    first_seen: OffsetDateTime,
    goal_minutes: i16,
}

fn quiet_of(settings: Option<&Settings>) -> Quiet {
    settings.map_or(Quiet::DEFAULT, |settings| Quiet {
        start: settings.quiet_start,
        end: settings.quiet_end,
    })
}

async fn counted_on(conn: &mut PgConnection, user_id: Uuid, date: Date) -> ApiResult<bool> {
    let found = study_days::day(conn, user_id, date)
        .await
        .map_err(store_error)?;
    Ok(found.is_some_and(|(seconds, _)| seconds >= COUNTED_SECONDS))
}

/// Study notifications delivered on the learner's day `date`.
async fn study_sent_on(
    conn: &mut PgConnection,
    user_id: Uuid,
    date: Date,
    tz: &str,
) -> ApiResult<i64> {
    let from = zone::day_start(conn, date, tz).await.map_err(store_error)?;
    let next = date.next_day().unwrap_or(date);
    let to = zone::day_start(conn, next, tz).await.map_err(store_error)?;
    store::study_sent_between(conn, user_id, from, to)
        .await
        .map_err(store_error)
}

async fn plan_slot(
    state: &AppState,
    conn: &mut PgConnection,
    profile: &LearnerProfile,
    slotted: &Slotted,
    now: OffsetDateTime,
) -> ApiResult<bool> {
    let user_id = slotted.user_id;
    let settings = store::settings(conn, user_id).await.map_err(store_error)?;
    if Settings::switched_off(settings.as_ref(), store::STUDY) {
        return Ok(false);
    }
    let last_study = daily::last_activity_before(conn, user_id, now)
        .await
        .map_err(store_error)?;
    let since = zone::local_date(conn, last_study.unwrap_or(slotted.first_seen), &profile.tz)
        .await
        .map_err(store_error)?;
    let yesterday = slotted.date.previous_day().unwrap_or(slotted.date);
    let counted = study::counted_days(conn, user_id).await?;
    let streak = study::streak::streak(&counted, slotted.date, now).current;
    let due = due_words(conn, user_id, now).await?;
    let quiet = quiet_of(settings.as_ref());
    let time_now = zone::local_time(conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    let facts = Facts {
        idle_days: (slotted.date - since).whole_days(),
        unopened: store::unopened_since(conn, user_id, now - rules::UNOPENED_AFTER)
            .await
            .map_err(store_error)?,
        sent_yesterday: study_sent_on(conn, user_id, yesterday, &profile.tz).await? > 0,
        streak,
        today_counted: counted_on(conn, user_id, slotted.date).await?,
        due_words: due,
        // A last call that would wait for the morning is too late to be of use.
        quiet: quiet.holds(slotted.time) || quiet.holds(time_now),
    };
    let Some(choice) = rules::choose(slotted.slot, &facts) else {
        return Ok(false);
    };
    let words_screen = if due > 0 {
        "vocab_review"
    } else {
        "daily_session"
    };
    let slot_key = format!("study:{}:{}", slotted.slot.number(), slotted.date);
    let (kind, params, screen, dedupe_key) = match choice {
        Choice::ReviewDue => {
            let seconds = u64::from(due) * REVIEW_SECONDS as u64;
            let params = json!({"count": due, "minutes": seconds.div_ceil(60)});
            ("REVIEW_DUE", params, "vocab_review", slot_key)
        }
        Choice::StudyReminder => {
            let params = json!({"minutes": slotted.goal_minutes});
            ("STUDY_REMINDER", params, "daily_session", slot_key)
        }
        Choice::StreakAtRisk => {
            let params = json!({"count": streak, "minutes": rules::STREAK_MINUTES});
            (store::STREAK_AT_RISK, params, words_screen, slot_key)
        }
        Choice::Comeback => {
            let key = format!("comeback:{since}");
            (store::COMEBACK, json!({}), "daily_session", key)
        }
    };
    let new = New {
        id: state.ids.next_id(),
        user_id,
        group: store::STUDY,
        kind,
        params,
        screen,
        target_id: None,
        dedupe_key,
        deliver_at: now,
    };
    store::insert(conn, &new, now).await.map_err(store_error)
}

async fn deliver_due(state: &AppState, now: OffsetDateTime, report: &mut Report) -> ApiResult<()> {
    let users = {
        let mut conn = state.pool.acquire().await?;
        store::users_with_due(&mut conn, now, BATCH)
            .await
            .map_err(store_error)?
    };
    for user_id in users {
        if let Err(error) = deliver_user(state, user_id, now, report).await {
            tracing::warn!(status = error.status(), "cannot deliver notifications");
            report.failed += 1;
        }
    }
    Ok(())
}

async fn deliver_user(
    state: &AppState,
    user_id: Uuid,
    now: OffsetDateTime,
    report: &mut Report,
) -> ApiResult<()> {
    // Read before the transaction: no call to another service while rows are held.
    let profile = profile::for_user(state, user_id, now).await;
    let tz = profile.tz.as_str();
    let mut tx = state.pool.begin().await?;
    if !store::try_lock_delivery(&mut tx, user_id)
        .await
        .map_err(store_error)?
    {
        return Ok(());
    }
    let rows = store::lock_due(&mut tx, user_id, now, BATCH)
        .await
        .map_err(store_error)?;
    let settings = store::settings(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    let quiet = quiet_of(settings.as_ref());
    let today = zone::local_date(&mut tx, now, tz)
        .await
        .map_err(store_error)?;
    let time = zone::local_time(&mut tx, now, tz)
        .await
        .map_err(store_error)?;
    let morning = zone::instant(&mut tx, quiet.ends_on(today, time), quiet.end, tz)
        .await
        .map_err(store_error)?;
    let today_counted = counted_on(&mut tx, user_id, today).await?;
    let mut study_sent_today = study_sent_on(&mut tx, user_id, today, tz).await?;
    let (mut delivered, mut cancelled) = (0, 0);
    for row in rows {
        let study = row.group == store::STUDY;
        let due = Due {
            study,
            account: row.group == store::ACCOUNT,
            last_call: row.kind == store::STREAK_AT_RISK,
            switched_off: Settings::switched_off(settings.as_ref(), &row.group),
            quiet_now: quiet.holds(time),
            today_counted,
            study_sent_today,
        };
        match rules::verdict(&due) {
            Verdict::Wait => store::postpone(&mut tx, user_id, row.id, morning)
                .await
                .map_err(store_error)?,
            Verdict::Cancel => {
                store::set_cancelled(&mut tx, user_id, row.id, now)
                    .await
                    .map_err(store_error)?;
                cancelled += 1;
            }
            Verdict::Send => {
                store::set_delivered(&mut tx, user_id, row.id, now)
                    .await
                    .map_err(store_error)?;
                let event = NewEvent {
                    name: CREATED_EVENT.to_owned(),
                    payload: json!({"notification_id": row.id, "group": row.group}),
                    user_id: Some(user_id),
                    trace_id: common::trace::current(),
                };
                state.outbox.enqueue(&mut tx, event).await?;
                delivered += 1;
                study_sent_today += i64::from(study);
            }
        }
    }
    tx.commit().await?;
    report.delivered += delivered;
    report.cancelled += cancelled;
    Ok(())
}
