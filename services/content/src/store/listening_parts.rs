//! The Listening parts of the learner's own tests that can be heard: finished, not trashed, not
//! withdrawn, with a question and audio on the part.

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::word_clips::searchable;

pub const MAX_PARTS: i64 = 200;

#[derive(Debug, Clone, FromRow)]
pub struct ListeningPart {
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub source_kind: String,
    pub level: Option<i16>,
    pub has_transcript: bool,
    pub done: bool,
    pub created_at: OffsetDateTime,
    pub number: Option<i32>,
}

/// The sections of `user_id` that have `part`, not done ones first, oldest first.
pub async fn list(
    pool: &PgPool,
    user_id: Uuid,
    part: i32,
) -> Result<Vec<ListeningPart>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT t.id AS test_id, s.id AS section_id, v.id AS version_id, t.source_kind, l.level, \
         EXISTS (SELECT 1 FROM transcripts tr \
                 JOIN transcript_sentences ts ON ts.transcript_id = tr.id \
                 WHERE tr.section_version_id = v.id AND tr.part = $2) AS has_transcript, \
         EXISTS (SELECT 1 FROM section_done d \
                 WHERE d.user_id = $1 AND d.section_id = s.id) AS done, \
         t.created_at, t.number \
         FROM tests t \
         JOIN sections s ON s.test_id = t.id AND s.skill = 'listening' \
         JOIN LATERAL (SELECT sv.id FROM section_versions sv \
                       WHERE sv.section_id = s.id AND sv.state = 'complete' \
                       ORDER BY sv.number DESC LIMIT 1) v ON true \
         LEFT JOIN ai_lessons l ON l.test_id = t.id AND l.owner_id = $1 \
         WHERE ",
        searchable!(),
        "AND EXISTS (SELECT 1 FROM questions q \
                     WHERE q.section_version_id = v.id AND q.part = $2) \
         AND EXISTS (SELECT 1 FROM section_audio a \
                     WHERE a.section_version_id = v.id AND a.part = $2) \
         ORDER BY done, t.created_at, t.number, s.id LIMIT $3"
    ))
    .bind(user_id)
    .bind(part)
    .bind(MAX_PARTS)
    .fetch_all(pool)
    .await
}
