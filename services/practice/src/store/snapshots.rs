//! The exam-safe copy of a section, written once with the attempt.

use sqlx::PgConnection;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::snapshot::Snapshot;

/// There is no update path: a snapshot is written with its attempt and never changed.
pub async fn insert(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    snapshot: &Snapshot,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO attempt_snapshots (attempt_id, content, created_at) VALUES ($1, $2, $3)",
    )
    .bind(attempt_id)
    .bind(Json(snapshot))
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn get(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<Option<Snapshot>, sqlx::Error> {
    let row: Option<(Json<Snapshot>,)> =
        sqlx::query_as("SELECT content FROM attempt_snapshots WHERE attempt_id = $1")
            .bind(attempt_id)
            .fetch_optional(conn)
            .await?;
    Ok(row.map(|(Json(snapshot),)| snapshot))
}
