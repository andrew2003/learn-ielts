//! The wrong answers that may become word cards, one row per error. Learner calls carry
//! `user_id`; the sweep takes rows of every learner and then works on each with its own.

use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

/// A row a sweep has taken for itself until the lease ends.
#[derive(Debug, Clone, Copy)]
pub struct Claimed {
    pub user_id: Uuid,
    pub error_id: Uuid,
    /// Failed tries in a row.
    pub tries: i32,
}

/// Puts the error in line, unless it was in line before.
pub async fn add(
    conn: &mut PgConnection,
    user_id: Uuid,
    error_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO error_words (user_id, error_id, next_at, created_at) \
         VALUES ($1, $2, $3, $3) ON CONFLICT (user_id, error_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(error_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Puts the error in line even when it was left out before; one with a card stays done.
pub async fn ask_again(
    conn: &mut PgConnection,
    user_id: Uuid,
    error_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO error_words (user_id, error_id, next_at, created_at) \
         VALUES ($1, $2, $3, $3) ON CONFLICT (user_id, error_id) DO UPDATE \
         SET state = 'pending', tries = 0, next_at = $3, claimed_until = NULL \
         WHERE error_words.state <> 'done'",
    )
    .bind(user_id)
    .bind(error_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn claim(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Claimed>, StoreError> {
    let rows = sqlx::query(
        "UPDATE error_words SET next_at = $2, claimed_until = $2 \
         WHERE (user_id, error_id) IN (\
         SELECT user_id, error_id FROM error_words WHERE state = 'pending' AND next_at <= $1 \
         ORDER BY next_at, created_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         RETURNING user_id, error_id, tries",
    )
    .bind(now)
    .bind(lease)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Claimed {
                user_id: row.try_get("user_id")?,
                error_id: row.try_get("error_id")?,
                tries: row.try_get("tries")?,
            })
        })
        .collect()
}

pub async fn reschedule(
    pool: &PgPool,
    claimed: &Claimed,
    tries: i32,
    next_at: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_words SET tries = $3, next_at = $4, claimed_until = NULL \
         WHERE user_id = $1 AND error_id = $2 AND state = 'pending'",
    )
    .bind(claimed.user_id)
    .bind(claimed.error_id)
    .bind(tries)
    .bind(next_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Locks the row while it still waits, so that only one sweep makes its card.
pub async fn lock_pending(
    tx: &mut Transaction<'_, Postgres>,
    claimed: &Claimed,
) -> Result<bool, StoreError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT error_id FROM error_words WHERE user_id = $1 AND error_id = $2 \
         AND state = 'pending' FOR UPDATE",
    )
    .bind(claimed.user_id)
    .bind(claimed.error_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(found.is_some())
}

/// Ends the row: `done` with its card, or `skipped` without one. A row a diagnosis asked
/// again for while it was being read (its lease is cleared) is not skipped.
pub async fn finish(
    conn: &mut PgConnection,
    claimed: &Claimed,
    card_id: Option<Uuid>,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_words SET state = $3, card_id = $4, claimed_until = NULL \
         WHERE user_id = $1 AND error_id = $2 AND state = 'pending' \
         AND ($3 = 'done' OR claimed_until IS NOT NULL)",
    )
    .bind(claimed.user_id)
    .bind(claimed.error_id)
    .bind(if card_id.is_some() { "done" } else { "skipped" })
    .bind(card_id)
    .execute(conn)
    .await?;
    Ok(())
}
