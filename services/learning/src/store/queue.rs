//! What the review queue and the game rounds read. Every query carries `user_id`.

use std::collections::HashMap;

use sqlx::types::Json;
use sqlx::{PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use crate::vocab::Memory;
use crate::vocab::card::Origin;
use crate::vocab::collocation::L1Match;
use crate::vocab::games::Others;
use crate::vocab::queue::{Candidate, State};

/// Cards read to pick wrong choices from.
const CHOICE_POOL: i64 = 100;

/// The cards that may be reviewed, and which of them are collocations.
#[derive(Debug, Default)]
pub struct Active {
    pub cards: Vec<Candidate>,
    /// How each collocation among the cards differs from Vietnamese.
    pub phrases: HashMap<Uuid, L1Match>,
}

/// The active cards with their enabled memories; `first_day` is left for the caller to set. A
/// collocation is among them once its steps are done.
pub async fn active_cards(conn: &mut PgConnection, user_id: Uuid) -> Result<Active, StoreError> {
    let rows = sqlx::query(
        "SELECT c.id, c.created_at, c.origin, \
         EXISTS (SELECT 1 FROM card_contexts x WHERE x.card_id = c.id \
                 AND x.user_id = c.user_id AND x.source_kind = 'error') AS error_context, \
         m.memory, m.reps, m.due_at, m.scheduled_due_at, k.l1_match \
         FROM cards c JOIN card_memories m ON m.card_id = c.id AND m.user_id = c.user_id \
         LEFT JOIN collocations k ON k.card_id = c.id AND k.user_id = c.user_id \
         WHERE c.user_id = $1 AND c.deleted_at IS NULL AND c.state = 'active' AND m.enabled \
         AND (c.kind = 'word' OR k.step = 'done') ORDER BY c.id",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    let mut cards: Vec<Candidate> = Vec::new();
    let mut phrases = HashMap::new();
    for row in rows {
        let card_id: Uuid = row.try_get("id")?;
        if cards.last().is_none_or(|card| card.card_id != card_id) {
            let origin: String = row.try_get("origin")?;
            cards.push(Candidate {
                card_id,
                created_at: row.try_get("created_at")?,
                origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
                error_context: row.try_get("error_context")?,
                first_day: None,
                memories: Vec::new(),
            });
            let l1_match: Option<String> = row.try_get("l1_match")?;
            if let Some(l1_match) = l1_match {
                let l1_match = L1Match::parse(&l1_match).ok_or(StoreError::Corrupt)?;
                phrases.insert(card_id, l1_match);
            }
        }
        let memory: String = row.try_get("memory")?;
        if let Some(card) = cards.last_mut() {
            card.memories.push(State {
                memory: Memory::parse(&memory).ok_or(StoreError::Corrupt)?,
                reps: row.try_get("reps")?,
                due_at: row.try_get("due_at")?,
                scheduled_due_at: row.try_get("scheduled_due_at")?,
            });
        }
    }
    for card in &mut cards {
        card.memories.sort_by_key(|state| state.memory);
    }
    Ok(Active { cards, phrases })
}

/// The reviews of one memory that still stand.
#[derive(Debug, Clone, Copy)]
pub struct Reviewed {
    pub card_id: Uuid,
    pub memory: Memory,
    pub first_day: Date,
    pub last_at: OffsetDateTime,
    pub today: bool,
}

/// One row per card and memory that has a review which was not undone, on any card.
pub async fn history(
    conn: &mut PgConnection,
    user_id: Uuid,
    today: Date,
) -> Result<Vec<Reviewed>, StoreError> {
    let rows = sqlx::query(
        "SELECT r.card_id, r.memory, min(r.local_date) AS first_day, \
         max(r.reviewed_at) AS last_at, bool_or(r.local_date = $2) AS today \
         FROM reviews r WHERE r.user_id = $1 AND r.undo_op_id IS NULL \
         AND NOT EXISTS (SELECT 1 FROM reviews u WHERE u.user_id = $1 \
                         AND u.undo_op_id = r.op_id) \
         GROUP BY r.card_id, r.memory",
    )
    .bind(user_id)
    .bind(today)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let memory: String = row.try_get("memory")?;
            Ok(Reviewed {
                card_id: row.try_get("card_id")?,
                memory: Memory::parse(&memory).ok_or(StoreError::Corrupt)?,
                first_day: row.try_get("first_day")?,
                last_at: row.try_get("last_at")?,
                today: row.try_get("today")?,
            })
        })
        .collect()
}

/// Words and collocations of some active word cards, picked at random.
pub async fn choice_pool(conn: &mut PgConnection, user_id: Uuid) -> Result<Others, StoreError> {
    let headwords: Vec<String> = sqlx::query_scalar(
        "SELECT headword FROM cards \
         WHERE user_id = $1 AND deleted_at IS NULL AND state = 'active' AND kind = 'word' \
         ORDER BY random() LIMIT $2",
    )
    .bind(user_id)
    .bind(CHOICE_POOL)
    .fetch_all(&mut *conn)
    .await?;
    let collocations: Vec<Json<Vec<String>>> = sqlx::query_scalar(
        "SELECT collocations FROM cards \
         WHERE user_id = $1 AND deleted_at IS NULL AND state = 'active' AND kind = 'word' \
         AND collocations <> '[]'::jsonb ORDER BY random() LIMIT $2",
    )
    .bind(user_id)
    .bind(CHOICE_POOL)
    .fetch_all(conn)
    .await?;
    Ok(Others {
        headwords,
        collocations: collocations.into_iter().flat_map(|list| list.0).collect(),
    })
}

/// The fields AI wrote on each of these cards.
pub async fn ai_fields(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<String>>, StoreError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT card_id, field FROM card_fields \
         WHERE user_id = $1 AND card_id = ANY($2) AND source = 'ai' ORDER BY card_id, field",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    let mut fields: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (card_id, field) in rows {
        fields.entry(card_id).or_default().push(field);
    }
    Ok(fields)
}
