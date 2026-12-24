//! Study days and the points for effort. Every query carries `user_id`.

use std::collections::HashMap;

use sqlx::{PgConnection, Row};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use super::activity::{MAX_ROWS, StudyError};

pub type Span = (OffsetDateTime, OffsetDateTime);

/// Holds back every other change of this learner's study days until the transaction ends.
pub async fn lock(conn: &mut PgConnection, user_id: Uuid) -> Result<(), StoreError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtext('learning.study'), hashtext($1::uuid::text))",
    )
    .bind(user_id)
    .execute(conn)
    .await?;
    Ok(())
}

fn spans_of(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Span>, StoreError> {
    rows.iter()
        .map(|row| Ok((row.try_get("from_at")?, row.try_get("to_at")?)))
        .collect()
}

pub async fn has_unzoned(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM activity_intervals WHERE user_id = $1 AND tz IS NULL)",
    )
    .bind(user_id)
    .fetch_one(conn)
    .await?)
}

/// Gives `tz` to the spans stored without a zone; answers those spans.
pub async fn fill_zone(
    conn: &mut PgConnection,
    user_id: Uuid,
    tz: &str,
) -> Result<Vec<Span>, StoreError> {
    let rows = sqlx::query(
        "UPDATE activity_intervals SET tz = $2 WHERE user_id = $1 AND tz IS NULL \
         RETURNING from_at, to_at",
    )
    .bind(user_id)
    .bind(tz)
    .fetch_all(conn)
    .await?;
    spans_of(&rows)
}

/// The calendar days of the zone that the spans touch.
pub async fn days_of(
    conn: &mut PgConnection,
    spans: &[Span],
    tz: &str,
) -> Result<Vec<Date>, StoreError> {
    let (from, to): (Vec<OffsetDateTime>, Vec<OffsetDateTime>) = spans.iter().copied().unzip();
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT d::date FROM unnest($1::timestamptz[], $2::timestamptz[]) \
          AS s(from_at, to_at) \
         CROSS JOIN LATERAL generate_series((s.from_at AT TIME ZONE $3)::date::timestamp, \
           ((s.to_at - interval '1 microsecond') AT TIME ZONE $3)::date::timestamp, \
           interval '1 day') AS d \
         ORDER BY 1",
    )
    .bind(from)
    .bind(to)
    .bind(tz)
    .fetch_all(conn)
    .await?)
}

/// Every day the learner has a span on, each span in its own zone.
pub async fn all_days(conn: &mut PgConnection, user_id: Uuid) -> Result<Vec<Date>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT d::date FROM activity_intervals a \
         CROSS JOIN LATERAL generate_series((a.from_at AT TIME ZONE a.tz)::date::timestamp, \
           ((a.to_at - interval '1 microsecond') AT TIME ZONE a.tz)::date::timestamp, \
           interval '1 day') AS d \
         WHERE a.user_id = $1 AND a.tz IS NOT NULL ORDER BY 1",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?)
}

/// The spans of the learner cut at local midnight of each span's own zone, for the asked days
/// (ascending). PostgreSQL does the cut, so days of 23 or 25 hours are right.
pub async fn pieces(
    conn: &mut PgConnection,
    user_id: Uuid,
    days: &[Date],
) -> Result<Vec<(Date, Span)>, StudyError> {
    let (Some(first), Some(last)) = (days.first(), days.last()) else {
        return Ok(Vec::new());
    };
    // Wide enough for every zone offset and the longest span: it only narrows the index scan.
    let margin = Duration::days(2);
    let rows = sqlx::query(
        "SELECT d::date AS day, \
          GREATEST(a.from_at, d AT TIME ZONE a.tz) AS from_at, \
          LEAST(a.to_at, (d + interval '1 day') AT TIME ZONE a.tz) AS to_at \
         FROM activity_intervals a \
         CROSS JOIN LATERAL generate_series((a.from_at AT TIME ZONE a.tz)::date::timestamp, \
           ((a.to_at - interval '1 microsecond') AT TIME ZONE a.tz)::date::timestamp, \
           interval '1 day') AS d \
         WHERE a.user_id = $1 AND a.tz IS NOT NULL AND a.from_at >= $2 AND a.from_at < $3 \
          AND d::date = ANY($4) \
         LIMIT $5",
    )
    .bind(user_id)
    .bind(first.midnight().assume_utc() - margin)
    .bind(last.midnight().assume_utc() + margin)
    .bind(days)
    .bind(MAX_ROWS + 1)
    .fetch_all(conn)
    .await
    .map_err(StoreError::from)?;
    if i64::try_from(rows.len()).unwrap_or(i64::MAX) > MAX_ROWS {
        return Err(StudyError::TooManySpans);
    }
    rows.iter()
        .map(|row| {
            let span = (row.try_get("from_at")?, row.try_get("to_at")?);
            Ok((row.try_get("day")?, span))
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(|error| StudyError::Store(error.into()))
}

/// One day of study as the overview shows it.
#[derive(Debug, sqlx::FromRow)]
pub struct DayTotal {
    pub day: Date,
    pub seconds: i32,
    pub goal_met: bool,
}

/// The stored days from `first` to `last`, both included, oldest first.
pub async fn between(
    conn: &mut PgConnection,
    user_id: Uuid,
    first: Date,
    last: Date,
) -> Result<Vec<DayTotal>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT day, seconds, goal_met_at IS NOT NULL AS goal_met FROM study_days \
         WHERE user_id = $1 AND day BETWEEN $2 AND $3 ORDER BY day",
    )
    .bind(user_id)
    .bind(first)
    .bind(last)
    .fetch_all(conn)
    .await?)
}

/// The daily goal of a stored day.
#[derive(Debug, Clone, Copy)]
pub struct Goal {
    pub minutes: i16,
    pub met_at: Option<OffsetDateTime>,
}

pub async fn goals(
    conn: &mut PgConnection,
    user_id: Uuid,
    days: &[Date],
) -> Result<HashMap<Date, Goal>, StoreError> {
    let rows = sqlx::query(
        "SELECT day, goal_minutes, goal_met_at FROM study_days \
         WHERE user_id = $1 AND day = ANY($2)",
    )
    .bind(user_id)
    .bind(days)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let goal = Goal {
                minutes: row.try_get("goal_minutes")?,
                met_at: row.try_get("goal_met_at")?,
            };
            Ok((row.try_get("day")?, goal))
        })
        .collect()
}

pub struct StoredDay {
    pub day: Date,
    pub seconds: i32,
    pub first_at: OffsetDateTime,
    pub last_at: OffsetDateTime,
    pub goal: Goal,
}

pub async fn put(
    conn: &mut PgConnection,
    user_id: Uuid,
    row: &StoredDay,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO study_days (user_id, day, seconds, first_at, last_at, goal_minutes, \
         goal_met_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (user_id, day) DO UPDATE SET seconds = EXCLUDED.seconds, \
          first_at = EXCLUDED.first_at, last_at = EXCLUDED.last_at, \
          goal_minutes = EXCLUDED.goal_minutes, goal_met_at = EXCLUDED.goal_met_at, \
          updated_at = EXCLUDED.updated_at",
    )
    .bind(user_id)
    .bind(row.day)
    .bind(row.seconds)
    .bind(row.first_at)
    .bind(row.last_at)
    .bind(row.goal.minutes)
    .bind(row.goal.met_at)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Keeps one entry per learner, day, code and reference: the same effort is paid once.
pub async fn add_points(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
    code: &str,
    ref_key: &str,
    points: i16,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO point_entries (user_id, day, code, ref_key, points, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(day)
    .bind(code)
    .bind(ref_key)
    .bind(points)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// What a learner did on one day: the seconds and the goal.
pub async fn day(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<Option<(i32, Goal)>, StoreError> {
    let row = sqlx::query(
        "SELECT seconds, goal_minutes, goal_met_at FROM study_days \
         WHERE user_id = $1 AND day = $2",
    )
    .bind(user_id)
    .bind(day)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("seconds")?,
            Goal {
                minutes: row.try_get("goal_minutes")?,
                met_at: row.try_get("goal_met_at")?,
            },
        ))
    })
    .transpose()
}

/// The days with at least `min_seconds` of study, oldest first, as `(day, first, last)`.
pub async fn days_with(
    conn: &mut PgConnection,
    user_id: Uuid,
    min_seconds: i32,
) -> Result<Vec<(Date, OffsetDateTime, OffsetDateTime)>, StoreError> {
    let rows = sqlx::query(
        "SELECT day, first_at, last_at FROM study_days \
         WHERE user_id = $1 AND seconds >= $2 ORDER BY day",
    )
    .bind(user_id)
    .bind(min_seconds)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("day")?,
                row.try_get("first_at")?,
                row.try_get("last_at")?,
            ))
        })
        .collect()
}
