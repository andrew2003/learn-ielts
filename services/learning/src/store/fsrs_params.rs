//! The schedule parameters fitted to a learner, by version. The newest one that is not retired
//! is in use. Parameters are never logged.

use sqlx::{PgConnection, PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::vocab::schedule::Parameters;

/// What the schedule of this learner is computed with.
pub async fn active(conn: &mut PgConnection, user_id: Uuid) -> Result<Parameters, StoreError> {
    let row = sqlx::query(
        "SELECT version, parameters FROM fsrs_params \
         WHERE user_id = $1 AND retired_at IS NULL ORDER BY version DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(Parameters::default());
    };
    Ok(Parameters {
        version: row.try_get("version")?,
        values: row.try_get("parameters")?,
    })
}

/// Stores a new set as the version after all earlier ones, retired ones included.
pub async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    values: &[f32],
    reviews_used: i32,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO fsrs_params (user_id, version, parameters, reviews_used, created_at) \
         SELECT $1, COALESCE(max(version), 1) + 1, $2, $3, $4 FROM fsrs_params \
         WHERE user_id = $1 ON CONFLICT (user_id, version) DO NOTHING",
    )
    .bind(user_id)
    .bind(values)
    .bind(reviews_used)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Takes the set in use away; its version. `None` when the learner has none but the built-in one.
pub async fn retire_newest(
    pool: &PgPool,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<Option<i32>, StoreError> {
    Ok(sqlx::query_scalar(
        "UPDATE fsrs_params SET retired_at = $2 WHERE user_id = $1 AND version = \
         (SELECT max(version) FROM fsrs_params WHERE user_id = $1 AND retired_at IS NULL) \
         RETURNING version",
    )
    .bind(user_id)
    .bind(now)
    .fetch_optional(pool)
    .await?)
}

/// Up to `limit` learners with enough new reviews for a fit, with how many reviews each has that
/// were not taken back. `newest_fit` is the latest moment a previous fit may have been made. The
/// order changes with `night`, so learners whose fit is never kept do not crowd out the others.
pub async fn due_for_a_fit(
    pool: &PgPool,
    min_reviews: i64,
    min_new: i64,
    newest_fit: OffsetDateTime,
    night: &str,
    limit: i64,
) -> Result<Vec<(Uuid, i64)>, StoreError> {
    let rows = sqlx::query_as(
        "WITH counted AS (\
             SELECT r.user_id, count(*) AS total FROM reviews r \
             WHERE r.undo_op_id IS NULL AND NOT EXISTS (SELECT 1 FROM reviews u \
                 WHERE u.user_id = r.user_id AND u.undo_op_id = r.op_id) \
             GROUP BY r.user_id), \
         fitted AS (\
             SELECT DISTINCT ON (user_id) user_id, reviews_used, created_at FROM fsrs_params \
             ORDER BY user_id, version DESC) \
         SELECT c.user_id, c.total FROM counted c LEFT JOIN fitted f ON f.user_id = c.user_id \
         WHERE c.total >= $1 AND (f.user_id IS NULL \
             OR (c.total - f.reviews_used >= $2 AND f.created_at <= $3)) \
         ORDER BY md5(c.user_id::text || $4) LIMIT $5",
    )
    .bind(min_reviews)
    .bind(min_new)
    .bind(newest_fit)
    .bind(night)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// The cards the learner has reviewed.
pub async fn reviewed_cards(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Uuid>, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT DISTINCT card_id FROM reviews WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(conn)
            .await?,
    )
}
