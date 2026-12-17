//! The stored speech: one row per owner, voice and text hash. The text is never here.

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::tts::{AudioView, Owner};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AudioRow {
    pub id: Uuid,
    pub voice_id: String,
    pub unit: String,
    pub object_key: String,
    pub content_type: String,
    pub duration_ms: i32,
}

impl AudioRow {
    /// The audio as the contract shows it, for a request that asked for `requested_voice_id`.
    pub fn view(&self, requested_voice_id: &str) -> AudioView {
        AudioView {
            audio_id: self.id,
            object_key: self.object_key.clone(),
            content_type: self.content_type.clone(),
            duration_ms: u32::try_from(self.duration_ms).unwrap_or(0),
            voice_id: self.voice_id.clone(),
            requested_voice_id: requested_voice_id.to_owned(),
            unit: self.unit.clone(),
        }
    }
}

pub struct NewAudio<'a> {
    pub id: Uuid,
    pub owner: Owner,
    pub voice_id: &'a str,
    pub text_sha256: &'a str,
    pub unit: &'a str,
    pub char_count: usize,
    pub object_key: &'a str,
    pub content_type: &'a str,
    pub byte_size: usize,
    pub duration_ms: u64,
    pub provider: &'a str,
    pub model: &'a str,
    pub profile_version: u32,
    pub now: OffsetDateTime,
}

const COLUMNS: &str = "id, voice_id, unit, object_key, content_type, duration_ms";

pub async fn find(
    pool: &PgPool,
    owner: Owner,
    voice_id: &str,
    text_sha256: &str,
) -> Result<Option<AudioRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM tts_audio \
         WHERE owner_key = $1 AND voice_id = $2 AND text_sha256 = $3"
    )))
    .bind(owner.key())
    .bind(voice_id)
    .bind(text_sha256)
    .fetch_optional(pool)
    .await
}

/// Stores the row, or returns the one that is already there (another job made it first).
pub async fn insert_or_get(pool: &PgPool, new: &NewAudio<'_>) -> Result<AudioRow, sqlx::Error> {
    let to_i32 = |value: usize| i32::try_from(value).unwrap_or(i32::MAX);
    sqlx::query(
        "INSERT INTO tts_audio (id, owner_key, owner_user_id, voice_id, text_sha256, unit, \
         char_count, object_key, content_type, byte_size, duration_ms, provider, model, \
         profile_version, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
         ON CONFLICT (owner_key, voice_id, text_sha256) DO NOTHING",
    )
    .bind(new.id)
    .bind(new.owner.key())
    .bind(new.owner.user_id())
    .bind(new.voice_id)
    .bind(new.text_sha256)
    .bind(new.unit)
    .bind(to_i32(new.char_count))
    .bind(new.object_key)
    .bind(new.content_type)
    .bind(to_i32(new.byte_size))
    .bind(i32::try_from(new.duration_ms).unwrap_or(i32::MAX))
    .bind(new.provider)
    .bind(new.model)
    .bind(i32::try_from(new.profile_version).unwrap_or(i32::MAX))
    .bind(new.now)
    .execute(pool)
    .await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM tts_audio \
         WHERE owner_key = $1 AND voice_id = $2 AND text_sha256 = $3"
    )))
    .bind(new.owner.key())
    .bind(new.voice_id)
    .bind(new.text_sha256)
    .fetch_one(pool)
    .await
}

/// The object keys of these audio rows that `user_id` may hear: their own and the system's.
pub async fn keys_for(
    pool: &PgPool,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, object_key FROM tts_audio WHERE id = ANY($1) \
         AND (owner_user_id IS NULL OR owner_user_id = $2)",
    )
    .bind(ids)
    .bind(user_id)
    .fetch_all(pool)
    .await
}
