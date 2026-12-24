//! The trash (F01-R31): a deleted test keeps all its rows and leaves every list; it can be
//! restored for `TRASH_DAYS`, then a sweeper deletes it for good. Deleting a test never touches
//! a file object or a practice score.

use sqlx::{FromRow, PgPool};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::reviews;
use crate::domain::library::TRASH_DAYS;

const SWEEP_BATCH: i64 = 50;
const BOOK_NUMBER_INDEX: &str = "tests_book_number_key";

#[derive(Debug, thiserror::Error)]
pub enum TrashError {
    #[error("not found")]
    NotFound,
    #[error("the number of the test in its book was taken")]
    NumberTaken,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, FromRow)]
pub struct TrashedRow {
    pub id: Uuid,
    pub title: String,
    pub source_kind: String,
    pub skills: Vec<String>,
    pub deleted_at: OffsetDateTime,
}

/// Puts a finished test of the owner in the trash. It stops being offered and shared, so a
/// restore never shares it again by itself. A test that is already there, one of somebody else
/// and one that does not exist are all `NotFound`.
pub async fn delete_test(
    pool: &PgPool,
    owner: Uuid,
    test_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), TrashError> {
    let mut tx = pool.begin().await?;
    let done = sqlx::query(
        "UPDATE tests SET deleted_at = $3, updated_at = $3, visibility = 'private', \
             shared_at = NULL \
         WHERE id = $2 AND owner_id = $1 AND state = 'complete' AND deleted_at IS NULL",
    )
    .bind(owner)
    .bind(test_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() != 1 {
        return Err(TrashError::NotFound);
    }
    reviews::cancel_open(&mut tx, now, owner, test_id).await?;
    tx.commit().await?;
    Ok(())
}

/// The trashed tests of the owner that can still be restored, newest first.
pub async fn list_trashed(
    pool: &PgPool,
    owner: Uuid,
    now: OffsetDateTime,
    limit: i64,
    after: Option<(OffsetDateTime, Uuid)>,
) -> Result<Vec<TrashedRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT t.id, t.title, t.source_kind, t.deleted_at, \
                ARRAY(SELECT s.skill FROM sections s \
                      WHERE s.test_id = t.id AND EXISTS ( \
                          SELECT 1 FROM section_versions v \
                          WHERE v.section_id = s.id AND v.state = 'complete') \
                      ORDER BY array_position(ARRAY['listening', 'reading', 'writing', 'speaking'], s.skill)) AS skills \
         FROM tests t \
         WHERE t.owner_id = $1 AND t.state = 'complete' AND t.deleted_at IS NOT NULL \
           AND t.deleted_at > $2 \
           AND ($3::timestamptz IS NULL OR (t.deleted_at, t.id) < ($3, $4)) \
         ORDER BY t.deleted_at DESC, t.id DESC LIMIT $5",
    )
    .bind(owner)
    .bind(now - Duration::days(TRASH_DAYS))
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(limit + 1)
    .fetch_all(pool)
    .await
}

/// Takes a test out of the trash within `TRASH_DAYS`. When another test took its number in the
/// book meanwhile it stays in the trash.
pub async fn restore_test(
    pool: &PgPool,
    owner: Uuid,
    test_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), TrashError> {
    let result = sqlx::query(
        "UPDATE tests SET deleted_at = NULL, updated_at = $3 \
         WHERE id = $2 AND owner_id = $1 AND state = 'complete' \
           AND deleted_at IS NOT NULL AND deleted_at > $4",
    )
    .bind(owner)
    .bind(test_id)
    .bind(now)
    .bind(now - Duration::days(TRASH_DAYS))
    .execute(pool)
    .await;
    match result {
        Ok(done) if done.rows_affected() == 1 => Ok(()),
        Ok(_) => Err(TrashError::NotFound),
        Err(sqlx::Error::Database(error)) if error.constraint() == Some(BOOK_NUMBER_INDEX) => {
            Err(TrashError::NumberTaken)
        }
        Err(error) => Err(error.into()),
    }
}

/// Deletes for good the tests that have been in the trash longer than `TRASH_DAYS`, at most one
/// batch. Their sections, labels and lessons go with them (cascade); files and the practice
/// scores are not touched. Returns how many tests went.
pub async fn purge_trashed(pool: &PgPool, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM tests WHERE id IN ( \
             SELECT id FROM tests WHERE deleted_at IS NOT NULL AND deleted_at <= $1 \
             ORDER BY deleted_at LIMIT $2 FOR UPDATE SKIP LOCKED)",
    )
    .bind(now - Duration::days(TRASH_DAYS))
    .bind(SWEEP_BATCH)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
