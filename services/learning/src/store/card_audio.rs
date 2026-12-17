//! The recorded sound of word cards, one row per card and accent. Learner calls carry
//! `user_id`; the sweep takes rows of every learner and then works on each with its own.

use std::collections::HashMap;

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::ai_media::Accent;

/// A row a sweep has taken for itself until the lease ends.
#[derive(Debug, Clone, Copy)]
pub struct Claimed {
    pub card_id: Uuid,
    pub user_id: Uuid,
    pub accent: Accent,
    /// The job that was making the sound.
    pub job_id: Option<Uuid>,
    /// Failed tries in a row.
    pub tries: i32,
}

/// The sounds that exist, by card.
pub type Ready = HashMap<Uuid, Vec<(Accent, Uuid)>>;

/// Where a row goes after a try.
pub enum Next {
    Ready {
        audio_id: Uuid,
    },
    /// No sound for now.
    None {
        at: OffsetDateTime,
    },
    /// Wait, then ask again; `job_id` when a job is making it.
    Again {
        job_id: Option<Uuid>,
        tries: i32,
        at: OffsetDateTime,
    },
}

fn accent_of(row: &PgRow) -> Result<Accent, StoreError> {
    let text: String = row.try_get("accent")?;
    Accent::parse(&text).ok_or(StoreError::Corrupt)
}

fn claimed_of(rows: &[PgRow]) -> Result<Vec<Claimed>, StoreError> {
    rows.iter()
        .map(|row| {
            Ok(Claimed {
                card_id: row.try_get("card_id")?,
                user_id: row.try_get("user_id")?,
                accent: accent_of(row)?,
                job_id: row.try_get("job_id")?,
                tries: row.try_get("tries")?,
            })
        })
        .collect()
}

/// Asks for both sounds of those of these cards that are live words of the learner and have no
/// row yet.
pub async fn request(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO card_audio (card_id, user_id, accent, next_at) \
         SELECT c.id, c.user_id, a.accent, $3 FROM cards c \
         CROSS JOIN (VALUES ('british'), ('american')) AS a (accent) \
         WHERE c.user_id = $1 AND c.id = ANY($2) AND c.kind = 'word' AND c.deleted_at IS NULL \
         ORDER BY c.id, a.accent ON CONFLICT (card_id, accent) DO NOTHING",
    )
    .bind(user_id)
    .bind(card_ids)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn ready(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<Ready, StoreError> {
    let rows = sqlx::query(
        "SELECT card_id, accent, audio_id FROM card_audio WHERE user_id = $1 \
         AND card_id = ANY($2) AND state = 'ready' ORDER BY card_id, accent",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    let mut ready = Ready::new();
    for row in &rows {
        ready
            .entry(row.try_get("card_id")?)
            .or_default()
            .push((accent_of(row)?, row.try_get("audio_id")?));
    }
    Ok(ready)
}

/// Jobs whose sound is due to be asked for again.
pub async fn claim_polls(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Claimed>, StoreError> {
    let rows = sqlx::query(
        "UPDATE card_audio SET next_at = $2 WHERE (card_id, accent) IN (\
         SELECT card_id, accent FROM card_audio WHERE job_id IS NOT NULL AND next_at <= $1 \
         ORDER BY next_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         RETURNING card_id, user_id, accent, job_id, tries",
    )
    .bind(now)
    .bind(lease)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    claimed_of(&rows)
}

/// Sounds of live cards due to be asked for the first time: at most `per_user` of one learner
/// are being made, and learners take turns.
pub async fn claim_starts(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    per_user: i64,
    limit: i64,
) -> Result<Vec<Claimed>, StoreError> {
    let mut tx = pool.begin().await?;
    // One sweep counts and claims at a time, so two cannot both fill the last place.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.card_audio'))")
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query(
        "WITH busy AS (\
             SELECT user_id, count(*) AS total FROM card_audio \
             WHERE job_id IS NOT NULL OR claimed_until > $1 GROUP BY user_id), \
         waiting AS (\
             SELECT a.card_id, a.accent, a.user_id, a.next_at, row_number() OVER (\
                 PARTITION BY a.user_id ORDER BY a.next_at, a.card_id, a.accent) AS place \
             FROM card_audio a JOIN cards c \
                 ON c.id = a.card_id AND c.user_id = a.user_id AND c.deleted_at IS NULL \
             WHERE a.state <> 'ready' AND a.job_id IS NULL AND a.next_at <= $1 \
             AND (a.claimed_until IS NULL OR a.claimed_until <= $1)), \
         picked AS (\
             SELECT w.card_id, w.accent FROM waiting w \
             LEFT JOIN busy b ON b.user_id = w.user_id \
             WHERE w.place <= $3 - COALESCE(b.total, 0) ORDER BY w.place, w.next_at LIMIT $4) \
         UPDATE card_audio a SET claimed_until = $2 FROM picked \
         WHERE a.card_id = picked.card_id AND a.accent = picked.accent \
         RETURNING a.card_id, a.user_id, a.accent, a.job_id, a.tries",
    )
    .bind(now)
    .bind(lease)
    .bind(per_user)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    claimed_of(&rows)
}

pub async fn keep(
    pool: &PgPool,
    claimed: &Claimed,
    next: Next,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    let (state, audio_id, job_id, tries, at) = match next {
        Next::Ready { audio_id } => (Some("ready"), Some(audio_id), None, 0, now),
        Next::None { at } => (Some("none"), None, None, 0, at),
        Next::Again { job_id, tries, at } => (None, None, job_id, tries, at),
    };
    sqlx::query(
        "UPDATE card_audio SET state = COALESCE($4, state), audio_id = $5, job_id = $6, \
         tries = $7, next_at = $8, claimed_until = NULL \
         WHERE card_id = $1 AND accent = $2 AND user_id = $3",
    )
    .bind(claimed.card_id)
    .bind(claimed.accent.as_str())
    .bind(claimed.user_id)
    .bind(state)
    .bind(audio_id)
    .bind(job_id)
    .bind(tries)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}
