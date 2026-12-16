//! The cards waiting for the background fill. A row lives from the request until the fill ends;
//! the card shows `pending` for as long. Learner calls carry `user_id`; the sweep takes rows of
//! every learner and then works on each with its own `user_id`.

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

/// A row a sweep has taken for itself until the lease ends.
#[derive(Debug, Clone, Copy)]
pub struct Claimed {
    pub card_id: Uuid,
    pub user_id: Uuid,
    pub request_id: Uuid,
    pub job_id: Option<Uuid>,
    /// Failed tries in a row.
    pub attempts: i32,
}

fn claimed_of(rows: &[PgRow]) -> Result<Vec<Claimed>, StoreError> {
    rows.iter()
        .map(|row| {
            Ok(Claimed {
                card_id: row.try_get("card_id")?,
                user_id: row.try_get("user_id")?,
                request_id: row.try_get("request_id")?,
                job_id: row.try_get("job_id")?,
                attempts: row.try_get("attempts")?,
            })
        })
        .collect()
}

/// Puts the card in line. The caller has checked that it is the learner's and locked it.
pub async fn request(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    request_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO card_autofill (card_id, user_id, request_id, next_at, created_at) \
         VALUES ($1, $2, $3, $4, $4) ON CONFLICT (card_id) DO NOTHING",
    )
    .bind(card_id)
    .bind(user_id)
    .bind(request_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    set_state(tx, user_id, card_id, "pending").await
}

async fn set_state(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    state: &str,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE cards SET autofill = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(card_id)
        .bind(state)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Jobs whose answer is due to be asked for.
pub async fn claim_polls(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Claimed>, StoreError> {
    let rows = sqlx::query(
        "UPDATE card_autofill SET next_at = $2 WHERE card_id IN (\
         SELECT card_id FROM card_autofill WHERE job_id IS NOT NULL AND next_at <= $1 \
         ORDER BY next_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         RETURNING card_id, user_id, request_id, job_id, attempts",
    )
    .bind(now)
    .bind(lease)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    claimed_of(&rows)
}

/// Cards whose job is due to be made: at most `per_user` of one learner are in flight, and
/// learners take turns, so a long list of one does not hold up the others.
pub async fn claim_starts(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    per_user: i64,
    limit: i64,
) -> Result<Vec<Claimed>, StoreError> {
    let mut tx = pool.begin().await?;
    // One sweep counts and claims at a time, so two cannot both fill the last place.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.autofill'))")
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query(
        "WITH busy AS (\
             SELECT user_id, count(*) AS total FROM card_autofill \
             WHERE job_id IS NOT NULL OR claimed_until > $1 GROUP BY user_id), \
         waiting AS (\
             SELECT card_id, user_id, next_at, row_number() OVER (\
                 PARTITION BY user_id ORDER BY next_at, created_at, card_id) AS place \
             FROM card_autofill WHERE job_id IS NULL AND next_at <= $1 \
             AND (claimed_until IS NULL OR claimed_until <= $1)), \
         picked AS (\
             SELECT w.card_id FROM waiting w LEFT JOIN busy b ON b.user_id = w.user_id \
             WHERE w.place <= $3 - COALESCE(b.total, 0) ORDER BY w.place, w.next_at LIMIT $4) \
         UPDATE card_autofill a SET claimed_until = $2, next_at = $2 FROM picked \
         WHERE a.card_id = picked.card_id \
         RETURNING a.card_id, a.user_id, a.request_id, a.job_id, a.attempts",
    )
    .bind(now)
    .bind(lease)
    .bind(per_user)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    claimed_of(&rows)
}

/// The next step of a row: the job it waits for (if made), the failed tries and when to go on.
pub async fn reschedule(
    pool: &PgPool,
    claimed: &Claimed,
    job_id: Option<Uuid>,
    attempts: i32,
    next_at: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE card_autofill SET job_id = $3, attempts = $4, next_at = $5, claimed_until = NULL \
         WHERE card_id = $1 AND request_id = $2 AND user_id = $6",
    )
    .bind(claimed.card_id)
    .bind(claimed.request_id)
    .bind(job_id)
    .bind(attempts)
    .bind(next_at)
    .bind(claimed.user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Ends the request: the card shows `state` and leaves the line. `false` when the row is no
/// longer there.
pub async fn finish(
    tx: &mut Transaction<'_, Postgres>,
    claimed: &Claimed,
    state: &str,
) -> Result<bool, StoreError> {
    let removed = sqlx::query(
        "DELETE FROM card_autofill WHERE card_id = $1 AND user_id = $2 AND request_id = $3",
    )
    .bind(claimed.card_id)
    .bind(claimed.user_id)
    .bind(claimed.request_id)
    .execute(&mut **tx)
    .await?;
    if removed.rows_affected() == 0 {
        return Ok(false);
    }
    set_state(tx, claimed.user_id, claimed.card_id, state).await?;
    Ok(true)
}
