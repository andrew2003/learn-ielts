//! Spans of study time. Every query carries `user_id`.

use sqlx::{PgPool, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::activity::{merge_intervals, seconds_in};

/// Most spans read for one period; beyond it the answer is an error, not a wrong number.
pub const MAX_ROWS: i64 = 20_000;

#[derive(Debug, Clone)]
pub struct NewInterval {
    pub op_id: Uuid,
    pub device: String,
    pub kind: String,
    pub ref_type: Option<String>,
    pub ref_id: Option<Uuid>,
    pub from: OffsetDateTime,
    pub to: OffsetDateTime,
}

/// `false` when this learner already has a span with this `op_id`.
pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    interval: &NewInterval,
    tz: &str,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO activity_intervals (user_id, op_id, device, kind, ref_type, ref_id, \
         from_at, to_at, created_at, tz) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (user_id, op_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(interval.op_id)
    .bind(&interval.device)
    .bind(&interval.kind)
    .bind(&interval.ref_type)
    .bind(interval.ref_id)
    .bind(interval.from)
    .bind(interval.to)
    .bind(now)
    .bind(tz)
    .execute(&mut **tx)
    .await?;
    Ok(done.rows_affected() == 1)
}

#[derive(Debug, thiserror::Error)]
pub enum StudyError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("too many spans in the period")]
    TooManySpans,
}

/// Seconds of study of one learner inside `[from, to)`: the union of their spans, so two
/// devices at once count once.
pub async fn study_seconds(
    pool: &PgPool,
    user_id: Uuid,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<i64, StudyError> {
    let rows = sqlx::query(
        "SELECT from_at, to_at FROM activity_intervals \
         WHERE user_id = $1 AND from_at < $3 AND to_at > $2 ORDER BY from_at LIMIT $4",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .bind(MAX_ROWS + 1)
    .fetch_all(pool)
    .await
    .map_err(StoreError::from)?;
    if i64::try_from(rows.len()).unwrap_or(i64::MAX) > MAX_ROWS {
        return Err(StudyError::TooManySpans);
    }
    let mut spans = Vec::with_capacity(rows.len());
    for row in &rows {
        let a: OffsetDateTime = row.try_get("from_at").map_err(StoreError::from)?;
        let b: OffsetDateTime = row.try_get("to_at").map_err(StoreError::from)?;
        spans.push((a, b));
    }
    Ok(seconds_in(&merge_intervals(&spans), from, to))
}
