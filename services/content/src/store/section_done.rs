//! The copy "this learner has finished this section". Only rows are added; a row is never
//! changed. It holds no answer, no score and no band.

use std::collections::BTreeSet;

use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

/// One finished attempt and the sections it covered.
pub struct Done<'a> {
    pub user_id: Uuid,
    pub attempt_id: Uuid,
    pub section_ids: &'a [Uuid],
    pub skill: &'a str,
    pub mode: &'a str,
    pub graded_at: OffsetDateTime,
}

/// One row per section; one that is there already (the same attempt again) is left alone.
pub async fn insert_done(
    tx: &mut Transaction<'_, Postgres>,
    done: &Done<'_>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO section_done (user_id, attempt_id, section_id, skill, mode, graded_at) \
         SELECT $1, $2, section_id, $4, $5, $6 FROM UNNEST($3::uuid[]) AS t(section_id) \
         ON CONFLICT (attempt_id, section_id) DO NOTHING",
    )
    .bind(done.user_id)
    .bind(done.attempt_id)
    .bind(done.section_ids)
    .bind(done.skill)
    .bind(done.mode)
    .bind(done.graded_at)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected())
}

/// Which of `ids` the user has finished. Another person's rows never count.
pub async fn done_section_ids(
    pool: &PgPool,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<BTreeSet<Uuid>, sqlx::Error> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT section_id FROM section_done WHERE user_id = $1 AND section_id = ANY($2)",
    )
    .bind(user_id)
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}
