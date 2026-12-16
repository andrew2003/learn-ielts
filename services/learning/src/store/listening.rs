//! The Listening level of a learner and the requests for AI lessons. Every query carries
//! `user_id`.

use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLevel {
    pub level: u8,
    pub reason: String,
    pub placed_at: OffsetDateTime,
}

fn level_from(row: &sqlx::postgres::PgRow) -> Result<StoredLevel, StoreError> {
    let level: i16 = row.try_get("level")?;
    Ok(StoredLevel {
        level: u8::try_from(level).map_err(|_| StoreError::Corrupt)?,
        reason: row.try_get("reason")?,
        placed_at: row.try_get("placed_at")?,
    })
}

/// `None`: the learner has not placed or skipped, so the level is the default.
pub async fn level_of(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<StoredLevel>, StoreError> {
    let row =
        sqlx::query("SELECT level, reason, placed_at FROM listening_levels WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(conn)
            .await?;
    row.as_ref().map(level_from).transpose()
}

/// One statement: the new placement replaces the old one.
pub async fn place(
    conn: &mut PgConnection,
    user_id: Uuid,
    level: u8,
    reason: &str,
    now: OffsetDateTime,
) -> Result<StoredLevel, StoreError> {
    let row = sqlx::query(
        "INSERT INTO listening_levels (user_id, level, reason, placed_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id) DO UPDATE SET level = EXCLUDED.level, reason = EXCLUDED.reason, \
            placed_at = EXCLUDED.placed_at \
         RETURNING level, reason, placed_at",
    )
    .bind(user_id)
    .bind(i16::from(level))
    .bind(reason)
    .bind(now)
    .fetch_one(conn)
    .await?;
    level_from(&row)
}

/// A request for a lesson that is in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlight {
    pub id: Uuid,
    pub level: u8,
    pub job_id: Option<Uuid>,
    pub created_at: OffsetDateTime,
}

pub async fn in_flight(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<InFlight>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, level, job_id, created_at FROM lesson_requests \
         WHERE user_id = $1 AND state = 'requested' ORDER BY created_at",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let level: i16 = row.try_get("level")?;
            Ok(InFlight {
                id: row.try_get("id")?,
                level: u8::try_from(level).map_err(|_| StoreError::Corrupt)?,
                job_id: row.try_get("job_id")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
}

/// Moves a request that is still in flight to `state`. `false` when another call did it first.
pub async fn finish_request(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    state: &str,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "UPDATE lesson_requests SET state = $3, updated_at = $4 \
         WHERE user_id = $1 AND id = $2 AND state = 'requested'",
    )
    .bind(user_id)
    .bind(id)
    .bind(state)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Makes the request. `false` when one is in flight for this learner and level already: the
/// unique index lets a concurrent call lose without an error.
pub async fn insert_request(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    level: u8,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO lesson_requests (id, user_id, level, state, created_at, updated_at) \
         VALUES ($1, $2, $3, 'requested', $4, $4) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(user_id)
    .bind(i16::from(level))
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn set_job(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    job_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE lesson_requests SET job_id = $3, updated_at = $4 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(job_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// What the limits of composing look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestFacts {
    /// Requests made since `day_start`.
    pub today: i64,
    /// Requests ever made (the accent rotates by it).
    pub total: i64,
    /// A request failed since `failed_since`.
    pub recent_failure: bool,
}

pub async fn request_facts(
    conn: &mut PgConnection,
    user_id: Uuid,
    day_start: OffsetDateTime,
    failed_since: OffsetDateTime,
) -> Result<RequestFacts, StoreError> {
    let row = sqlx::query(
        "SELECT count(*) FILTER (WHERE created_at >= $2) AS today, count(*) AS total, \
         bool_or(state = 'failed' AND updated_at > $3) AS recent_failure \
         FROM lesson_requests WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(day_start)
    .bind(failed_since)
    .fetch_one(conn)
    .await?;
    Ok(RequestFacts {
        today: row.try_get("today")?,
        total: row.try_get("total")?,
        recent_failure: row
            .try_get::<Option<bool>, _>("recent_failure")?
            .unwrap_or(false),
    })
}
