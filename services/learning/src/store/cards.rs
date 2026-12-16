//! Cards and their memories. Every query carries `user_id`.

use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::vocab::{headword_key, meaning_key};

/// A card to add. The keys that make it one meaning of one word are computed here.
#[derive(Debug, Clone)]
pub struct NewCard {
    pub id: Uuid,
    pub user_id: Uuid,
    pub headword: String,
    pub sense_id: Option<Uuid>,
    pub pos: Option<String>,
    pub ipa_uk: Option<String>,
    pub ipa_us: Option<String>,
    pub meaning_vi: Option<String>,
    pub meaning_en: Option<String>,
    pub word_family: Vec<String>,
    pub topic: Option<String>,
    pub cefr: Option<String>,
    pub note: Option<String>,
    /// The word was not found in the dictionary.
    pub needs_check: bool,
    /// Whether the "use" memory starts switched on (F07-R03).
    pub use_memory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    Created(Uuid),
    /// The learner already has this meaning of this word.
    Exists(Uuid),
}

/// Adds the card with its three memories, unless the learner has a live card for the same word
/// and meaning. Two calls at once make one card.
pub async fn insert_card(
    tx: &mut Transaction<'_, Postgres>,
    card: &NewCard,
    now: OffsetDateTime,
) -> Result<Inserted, StoreError> {
    let word = headword_key(&card.headword);
    let meaning = meaning_key(
        card.sense_id,
        card.pos.as_deref(),
        card.meaning_en.as_deref(),
        card.meaning_vi.as_deref(),
    );
    // The unique index makes a second call wait for the first and then insert nothing.
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO cards (id, user_id, headword, headword_key, meaning_key, sense_id, pos, \
         ipa_uk, ipa_us, meaning_vi, meaning_en, word_family, topic, cefr, note, needs_check, \
         created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, \
         $17) \
         ON CONFLICT (user_id, headword_key, meaning_key) WHERE deleted_at IS NULL \
         DO NOTHING RETURNING id",
    )
    .bind(card.id)
    .bind(card.user_id)
    .bind(card.headword.trim())
    .bind(&word)
    .bind(&meaning)
    .bind(card.sense_id)
    .bind(&card.pos)
    .bind(&card.ipa_uk)
    .bind(&card.ipa_us)
    .bind(&card.meaning_vi)
    .bind(&card.meaning_en)
    .bind(Json(&card.word_family))
    .bind(&card.topic)
    .bind(&card.cefr)
    .bind(&card.note)
    .bind(card.needs_check)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await?;

    let Some(id) = created else {
        let existing = sqlx::query_scalar(
            "SELECT id FROM cards WHERE user_id = $1 AND headword_key = $2 \
             AND meaning_key = $3 AND deleted_at IS NULL",
        )
        .bind(card.user_id)
        .bind(&word)
        .bind(&meaning)
        .fetch_one(&mut **tx)
        .await?;
        return Ok(Inserted::Exists(existing));
    };
    sqlx::query(
        "INSERT INTO card_memories (card_id, memory, user_id, enabled) \
         VALUES ($1, 'read', $2, true), ($1, 'listen', $2, true), ($1, 'use', $2, $3)",
    )
    .bind(id)
    .bind(card.user_id)
    .bind(card.use_memory)
    .execute(&mut **tx)
    .await?;
    Ok(Inserted::Created(id))
}
