//! Highlights, notes and marks of an attempt: one list with a version, replaced as a whole.

use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

/// The stored list and its version; no list yet is version 0 with no items.
pub async fn get(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<(Vec<Value>, i32), sqlx::Error> {
    let row: Option<(Json<Vec<Value>>, i32)> =
        sqlx::query_as("SELECT items, version FROM attempt_annotations WHERE attempt_id = $1")
            .bind(attempt_id)
            .fetch_optional(conn)
            .await?;
    Ok(row.map_or((Vec::new(), 0), |(Json(items), version)| (items, version)))
}

/// Replaces the whole list in one statement; the version is the old one plus one. The caller
/// holds the attempt row locked, so the version it checked is still the stored one.
pub async fn replace(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    items: &[Value],
    now: OffsetDateTime,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO attempt_annotations (attempt_id, version, items, updated_at) \
         VALUES ($1, 1, $2, $3) \
         ON CONFLICT (attempt_id) DO UPDATE SET version = attempt_annotations.version + 1, \
         items = EXCLUDED.items, updated_at = EXCLUDED.updated_at \
         RETURNING version",
    )
    .bind(attempt_id)
    .bind(Json(items))
    .bind(now)
    .fetch_one(conn)
    .await
}
