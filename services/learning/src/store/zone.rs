//! A learner's calendar, computed in PostgreSQL from their IANA zone name, so that days that
//! are 23 or 25 hours long and the shift of summer time are the database's problem. A zone name
//! the database does not know makes these queries fail: check it with [`is_zone`] first.

use sqlx::PgConnection;
use time::{Date, OffsetDateTime, Time};

use super::StoreError;

/// Whether the database knows the zone.
pub async fn is_zone(conn: &mut PgConnection, tz: &str) -> Result<bool, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
            .bind(tz)
            .fetch_one(conn)
            .await?,
    )
}

/// The calendar day of an instant in the zone.
pub async fn local_date(
    conn: &mut PgConnection,
    at: OffsetDateTime,
    tz: &str,
) -> Result<Date, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT (($1::timestamptz AT TIME ZONE $2))::date")
            .bind(at)
            .bind(tz)
            .fetch_one(conn)
            .await?,
    )
}

/// The clock time of an instant in the zone.
pub async fn local_time(
    conn: &mut PgConnection,
    at: OffsetDateTime,
    tz: &str,
) -> Result<Time, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT (($1::timestamptz AT TIME ZONE $2))::time")
            .bind(at)
            .bind(tz)
            .fetch_one(conn)
            .await?,
    )
}

/// The instant of a clock time of a day in the zone.
pub async fn instant(
    conn: &mut PgConnection,
    day: Date,
    time: Time,
    tz: &str,
) -> Result<OffsetDateTime, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT ($1::date + $2::time) AT TIME ZONE $3")
            .bind(day)
            .bind(time)
            .bind(tz)
            .fetch_one(conn)
            .await?,
    )
}

/// The instant the day starts in the zone.
pub async fn day_start(
    conn: &mut PgConnection,
    day: Date,
    tz: &str,
) -> Result<OffsetDateTime, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT ($1::date)::timestamp AT TIME ZONE $2")
            .bind(day)
            .bind(tz)
            .fetch_one(conn)
            .await?,
    )
}

/// The instant the week of `at` starts (Monday 00:00) in the zone.
pub async fn week_start(
    conn: &mut PgConnection,
    at: OffsetDateTime,
    tz: &str,
) -> Result<OffsetDateTime, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT date_trunc('week', $1::timestamptz AT TIME ZONE $2) AT TIME ZONE $2",
    )
    .bind(at)
    .bind(tz)
    .fetch_one(conn)
    .await?)
}
