//! What the vocabulary statistics are computed from: the learner's live word cards and the
//! reviews that count. Every query carries `user_id`.

use std::collections::BTreeMap;

use sqlx::{PgConnection, Row};
use time::Date;
use uuid::Uuid;

use super::StoreError;
use crate::vocab::Memory;
use crate::vocab::progress::{Counted, Schedule, Word};

fn memory_of(text: &str) -> Result<Memory, StoreError> {
    Memory::parse(text).ok_or(StoreError::Corrupt)
}

/// Every live word card with its memories.
pub async fn words(conn: &mut PgConnection, user_id: Uuid) -> Result<Vec<Word>, StoreError> {
    let rows = sqlx::query(
        "SELECT c.id, c.state, c.topic, m.memory, m.enabled, m.reps, m.stability, m.due_at \
         FROM cards c JOIN card_memories m ON m.card_id = c.id AND m.user_id = c.user_id \
         WHERE c.user_id = $1 AND c.kind = 'word' AND c.deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    let mut words = BTreeMap::new();
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let memory: String = row.try_get("memory")?;
        let schedule = Schedule {
            memory: memory_of(&memory)?,
            enabled: row.try_get("enabled")?,
            reps: row.try_get("reps")?,
            stability: row.try_get("stability")?,
            due_at: row.try_get("due_at")?,
        };
        let state: String = row.try_get("state")?;
        let topic: Option<String> = row.try_get("topic")?;
        words
            .entry(id)
            .or_insert_with(|| Word {
                id,
                state,
                topic,
                memories: Vec::new(),
            })
            .memories
            .push(schedule);
    }
    Ok(words.into_values().collect())
}

/// The reviews of live word cards that count: not undone, the first of their study day for the
/// card and memory, and not the first ever. Only those from `since` on, and the latest of each
/// card and memory whatever its age.
pub async fn counted(
    conn: &mut PgConnection,
    user_id: Uuid,
    since: Date,
) -> Result<Vec<Counted>, StoreError> {
    let rows = sqlx::query(
        "WITH ranked AS (\
             SELECT r.card_id, r.memory, r.rating, r.local_date, r.reviewed_at, r.op_id, \
             row_number() OVER (PARTITION BY r.card_id, r.memory, r.local_date \
                 ORDER BY r.reviewed_at, r.op_id) AS in_day, \
             row_number() OVER (PARTITION BY r.card_id, r.memory \
                 ORDER BY r.reviewed_at, r.op_id) AS ever \
             FROM reviews r \
             JOIN cards c ON c.id = r.card_id AND c.user_id = r.user_id \
             WHERE r.user_id = $1 AND c.kind = 'word' AND c.deleted_at IS NULL \
             AND r.undo_op_id IS NULL AND NOT EXISTS (\
                 SELECT 1 FROM reviews u WHERE u.user_id = $1 AND u.undo_op_id = r.op_id)), \
         counted AS (\
             SELECT card_id, memory, local_date, rating <> 'again' AS recalled, \
             row_number() OVER (PARTITION BY card_id, memory \
                 ORDER BY reviewed_at DESC, op_id DESC) AS newest \
             FROM ranked WHERE in_day = 1 AND ever > 1) \
         SELECT card_id, memory, recalled, local_date >= $2 AS recent, newest = 1 AS latest \
         FROM counted WHERE local_date >= $2 OR newest = 1",
    )
    .bind(user_id)
    .bind(since)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let memory: String = row.try_get("memory")?;
            Ok(Counted {
                card_id: row.try_get("card_id")?,
                memory: memory_of(&memory)?,
                recalled: row.try_get("recalled")?,
                recent: row.try_get("recent")?,
                latest: row.try_get("latest")?,
            })
        })
        .collect()
}
