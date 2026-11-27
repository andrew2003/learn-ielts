//! Reads for the exam snapshot of a section.

use std::collections::BTreeMap;

use sqlx::PgPool;
use uuid::Uuid;

/// The stored id of each question of a version, by number.
pub async fn question_ids(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<BTreeMap<i32, Uuid>, sqlx::Error> {
    let rows: Vec<(i32, Uuid)> =
        sqlx::query_as("SELECT number, id FROM questions WHERE section_version_id = $1")
            .bind(version_id)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

/// The SHA-256 of each of the owner's files in `file_ids`.
pub async fn file_hashes(
    pool: &PgPool,
    owner_id: Uuid,
    file_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, sqlx::Error> {
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, sha256 FROM files WHERE owner_id = $1 AND id = ANY($2)")
            .bind(owner_id)
            .bind(file_ids)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}
