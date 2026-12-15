//! The stored ids of the transcripts of a version.

use std::collections::BTreeMap;

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::tree::TranscriptSource;

/// `(part, source)` to the id of the transcript, for a version the caller was already allowed to
/// read.
pub async fn transcript_ids(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<BTreeMap<(i32, TranscriptSource), Uuid>, sqlx::Error> {
    let rows: Vec<(Uuid, i32, String)> =
        sqlx::query_as("SELECT id, part, source FROM transcripts WHERE section_version_id = $1")
            .bind(version_id)
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, part, source)| Some(((part, TranscriptSource::parse(&source)?), id)))
        .collect())
}
