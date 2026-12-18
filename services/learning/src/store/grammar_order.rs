//! The order of the grammar topics a learner chose. Every query carries `user_id`.

use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::grammar::order::Mode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub mode: Mode,
    pub topic_codes: Vec<String>,
}

/// The saved order, or `None` when the learner never chose (the map order).
pub async fn find(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<Stored>, StoreError> {
    let row = sqlx::query("SELECT mode, topic_codes FROM grammar_topic_order WHERE user_id = $1")
        .bind(user_id)
        .fetch_optional(conn)
        .await?;
    row.map(|row| {
        let mode: String = row.try_get("mode")?;
        Ok(Stored {
            mode: Mode::parse(&mode).ok_or(StoreError::Corrupt)?,
            topic_codes: row.try_get("topic_codes")?,
        })
    })
    .transpose()
}

/// Saves the order. Only `custom` keeps a list.
pub async fn save(
    conn: &mut PgConnection,
    user_id: Uuid,
    stored: &Stored,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO grammar_topic_order (user_id, mode, topic_codes, updated_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id) DO UPDATE SET mode = EXCLUDED.mode, \
          topic_codes = EXCLUDED.topic_codes, updated_at = EXCLUDED.updated_at",
    )
    .bind(user_id)
    .bind(stored.mode.as_str())
    .bind(&stored.topic_codes)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}
