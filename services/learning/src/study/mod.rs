//! Study days (F12-R07, F13-R10, F15-R01): the seconds of each calendar day, rebuilt from the
//! spans of study whenever one arrives, and the bonus for the daily goal. A day is the calendar
//! day of the zone the learner had when the span was stored, so a later change of zone moves
//! nothing. Rows are rebuilt, never added to, so late and repeated spans give the same result.

use std::collections::BTreeMap;

use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::activity::{merge_intervals, seconds_in};
use crate::api::error::ApiResult;
use crate::api::errors::store_error;
use crate::api::study_plan::plan_of;
use crate::app::AppState;
use crate::identity::profile::{self, LearnerProfile};
use crate::store::activity::StudyError;
use crate::store::study_days::{self, Goal, Span, StoredDay};
use crate::store::zone;

pub mod streak;

use streak::CountedDay;

/// A day counts for the streak from this many seconds of study (F15-R01).
pub const COUNTED_SECONDS: i32 = 5 * 60;
pub const GOAL_CODE: &str = "DAILY_GOAL";
pub const GOAL_POINTS: i16 = 10;

/// The learner now: their zone, their day and the minutes their plan asks of it.
pub struct Learner {
    pub tz: String,
    pub today: Date,
    pub goal_minutes: i16,
}

pub async fn learner(
    conn: &mut PgConnection,
    user_id: Uuid,
    profile: &LearnerProfile,
    now: OffsetDateTime,
) -> ApiResult<Learner> {
    let today = zone::local_date(conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    let planned = plan_of(conn, user_id, profile, today).await?.minutes;
    Ok(Learner {
        tz: profile.tz.clone(),
        today,
        goal_minutes: i16::try_from(planned).unwrap_or(i16::MAX),
    })
}

fn study_error(error: StudyError) -> crate::api::error::ApiError {
    tracing::error!(error = %error, "cannot add up the study days");
    common::problem::Problem::internal().into()
}

/// Rebuilds the days (ascending) from the spans. The caller holds the study lock.
async fn rebuild(
    conn: &mut PgConnection,
    user_id: Uuid,
    learner: &Learner,
    days: &[Date],
    now: OffsetDateTime,
) -> ApiResult<()> {
    let mut by_day: BTreeMap<Date, Vec<Span>> = BTreeMap::new();
    for (day, span) in study_days::pieces(conn, user_id, days)
        .await
        .map_err(study_error)?
    {
        by_day.entry(day).or_default().push(span);
    }
    let goals = study_days::goals(conn, user_id, days)
        .await
        .map_err(store_error)?;
    for (day, spans) in by_day {
        let merged = merge_intervals(&spans);
        let (Some(&(first_at, _)), Some(&(_, last_at))) = (merged.first(), merged.last()) else {
            continue;
        };
        let seconds = i32::try_from(seconds_in(&merged, first_at, last_at)).unwrap_or(i32::MAX);
        let stored = goals.get(&day).copied();
        // Today follows the plan until the goal is met; a past day keeps what it had.
        let minutes = match stored {
            Some(goal) if day != learner.today || goal.met_at.is_some() => goal.minutes,
            _ => learner.goal_minutes,
        };
        let already_met = stored.and_then(|goal| goal.met_at);
        let reached = seconds >= i32::from(minutes) * 60;
        let row = StoredDay {
            day,
            seconds,
            first_at,
            last_at,
            goal: Goal {
                minutes,
                met_at: already_met.or_else(|| reached.then_some(now)),
            },
        };
        study_days::put(conn, user_id, &row, now)
            .await
            .map_err(store_error)?;
        if already_met.is_none() && reached {
            study_days::add_points(conn, user_id, day, GOAL_CODE, "", GOAL_POINTS, now)
                .await
                .map_err(store_error)?;
        }
    }
    Ok(())
}

/// Rebuilds every day touched by the new `spans` (stored in the learner's zone) and by older
/// spans that had no zone yet. The caller holds the study lock.
pub async fn refresh(
    conn: &mut PgConnection,
    user_id: Uuid,
    learner: &Learner,
    mut spans: Vec<Span>,
    now: OffsetDateTime,
) -> ApiResult<()> {
    spans.extend(
        study_days::fill_zone(conn, user_id, &learner.tz)
            .await
            .map_err(store_error)?,
    );
    if spans.is_empty() {
        return Ok(());
    }
    let days = study_days::days_of(conn, &spans, &learner.tz)
        .await
        .map_err(store_error)?;
    rebuild(conn, user_id, learner, &days, now).await
}

/// Brings the stored days up to date before they are read: spans without a zone get one, and
/// an unmet goal of today follows the plan. Writes nothing when there is nothing to change.
pub async fn up_to_date(
    state: &AppState,
    user_id: Uuid,
    profile: &LearnerProfile,
    now: OffsetDateTime,
) -> ApiResult<Learner> {
    let mut conn = state.pool.acquire().await?;
    let learner = learner(&mut conn, user_id, profile, now).await?;
    let unzoned = study_days::has_unzoned(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let today = study_days::day(&mut conn, user_id, learner.today)
        .await
        .map_err(store_error)?;
    let goal_moved = today
        .is_some_and(|(_, goal)| goal.met_at.is_none() && goal.minutes != learner.goal_minutes);
    drop(conn);
    if !unzoned && !goal_moved {
        return Ok(learner);
    }
    let mut tx = state.pool.begin().await?;
    study_days::lock(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    refresh(&mut tx, user_id, &learner, Vec::new(), now).await?;
    if goal_moved {
        rebuild(&mut tx, user_id, &learner, &[learner.today], now).await?;
    }
    tx.commit().await?;
    Ok(learner)
}

/// The days of the learner that count for the streak, oldest first.
pub async fn counted_days(conn: &mut PgConnection, user_id: Uuid) -> ApiResult<Vec<CountedDay>> {
    let rows = study_days::days_with(conn, user_id, COUNTED_SECONDS)
        .await
        .map_err(store_error)?;
    Ok(rows
        .into_iter()
        .map(|(day, first_at, last_at)| CountedDay {
            day,
            first_at,
            last_at,
        })
        .collect())
}

/// Rebuilds every study day of the learner from their spans. Goals that are met stay.
pub async fn recompute_all(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    let now = state.clock.now();
    let profile = profile::for_user(state, user_id, now).await;
    let mut tx = state.pool.begin().await?;
    study_days::lock(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    let learner = learner(&mut tx, user_id, &profile, now).await?;
    study_days::fill_zone(&mut tx, user_id, &learner.tz)
        .await
        .map_err(store_error)?;
    let days = study_days::all_days(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    rebuild(&mut tx, user_id, &learner, &days, now).await?;
    tx.commit().await?;
    Ok(())
}
