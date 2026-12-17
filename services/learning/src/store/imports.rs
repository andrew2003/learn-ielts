//! Previewed word lists waiting to be saved. Every query carries `user_id`. The rows hold the
//! learner's own text: never logged.

use sqlx::types::Json;
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::vocab::import;

/// The word and Vietnamese meaning of the learner's live word cards among these words.
pub async fn saved_words(
    pool: &PgPool,
    user_id: Uuid,
    keys: &[String],
) -> Result<Vec<(String, Option<String>)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT headword_key, meaning_vi FROM cards \
         WHERE user_id = $1 AND deleted_at IS NULL AND kind = 'word' \
         AND headword_key = ANY($2)",
    )
    .bind(user_id)
    .bind(keys)
    .fetch_all(pool)
    .await?)
}

/// Keeps a preview until `expires_at` and drops the learner's previews that ran out.
pub async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    import_id: Uuid,
    rows: &[import::Row],
    now: OffsetDateTime,
    expires_at: OffsetDateTime,
) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM card_imports WHERE user_id = $1 AND expires_at <= $2")
        .bind(user_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO card_imports (id, user_id, rows, created_at, expires_at) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(import_id)
    .bind(user_id)
    .bind(Json(rows))
    .bind(now)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug)]
pub struct Preview {
    pub rows: Vec<import::Row>,
    pub expires_at: OffsetDateTime,
    pub committed: bool,
}

/// The learner's preview, locked until the transaction ends, so that it is saved once.
pub async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    import_id: Uuid,
) -> Result<Option<Preview>, StoreError> {
    let row = sqlx::query(
        "SELECT rows, expires_at, committed_at IS NOT NULL AS committed FROM card_imports \
         WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(import_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    row.map(|row| {
        Ok(Preview {
            rows: row.try_get::<Json<Vec<import::Row>>, _>("rows")?.0,
            expires_at: row.try_get("expires_at")?,
            committed: row.try_get("committed")?,
        })
    })
    .transpose()
}

pub async fn mark_committed(
    conn: &mut PgConnection,
    user_id: Uuid,
    import_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE card_imports SET committed_at = $3 WHERE id = $1 AND user_id = $2")
        .bind(import_id)
        .bind(user_id)
        .bind(now)
        .execute(conn)
        .await?;
    Ok(())
}
