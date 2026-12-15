//! Dictation results and the level of each learner. Every query carries `user_id`.

use sqlx::{PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::dictation::{self, Change, Level, State};

/// A checked result as the learner sent it.
#[derive(Debug, Clone)]
pub struct NewResult {
    pub op_id: Uuid,
    pub section_id: Uuid,
    pub sentence_id: Uuid,
    pub level: Level,
    pub input: String,
    pub total: i16,
    pub correct: i16,
    pub missing: i16,
    pub extra: i16,
    pub misspelled: i16,
    pub wrong_form: i16,
    pub ratio: f64,
    pub hints_used: i16,
    pub duration_ms: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub next_level: Level,
    pub change: Change,
}

/// Saves the result and moves the learner's level once. The same `op_id` again answers what
/// was stored and changes nothing. The state row is locked, so parallel sends of one learner
/// are applied one after the other.
pub async fn save(
    pool: &PgPool,
    user_id: Uuid,
    result: &NewResult,
    now: OffsetDateTime,
) -> Result<Saved, StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO dictation_state (user_id, updated_at) VALUES ($1, $2) \
         ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let row = sqlx::query(
        "SELECT level, up_streak, down_streak FROM dictation_state \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    let level: String = row.try_get("level")?;
    let state = State {
        level: Level::parse(&level).ok_or(StoreError::Corrupt)?,
        up_streak: row.try_get("up_streak")?,
        down_streak: row.try_get("down_streak")?,
    };

    let stored = sqlx::query(
        "SELECT next_level, change FROM dictation_results WHERE user_id = $1 AND op_id = $2",
    )
    .bind(user_id)
    .bind(result.op_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(stored) = stored {
        let next_level: String = stored.try_get("next_level")?;
        let change: String = stored.try_get("change")?;
        return Ok(Saved {
            next_level: Level::parse(&next_level).ok_or(StoreError::Corrupt)?,
            change: Change::parse(&change).ok_or(StoreError::Corrupt)?,
        });
    }

    let (next_state, next_level, change) = dictation::apply(state, result.level, result.ratio);
    sqlx::query(
        "UPDATE dictation_state SET level = $2, up_streak = $3, down_streak = $4, updated_at = $5 \
         WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(next_state.level.as_str())
    .bind(next_state.up_streak)
    .bind(next_state.down_streak)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO dictation_results (user_id, op_id, section_id, sentence_id, level, input, \
         total, correct, missing, extra, misspelled, wrong_form, ratio, hints_used, duration_ms, \
         next_level, change, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::float8::numeric, $14, \
         $15, $16, $17, $18)",
    )
    .bind(user_id)
    .bind(result.op_id)
    .bind(result.section_id)
    .bind(result.sentence_id)
    .bind(result.level.as_str())
    .bind(&result.input)
    .bind(result.total)
    .bind(result.correct)
    .bind(result.missing)
    .bind(result.extra)
    .bind(result.misspelled)
    .bind(result.wrong_form)
    .bind(result.ratio)
    .bind(result.hints_used)
    .bind(result.duration_ms)
    .bind(next_level.as_str())
    .bind(change.as_str())
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Saved { next_level, change })
}
