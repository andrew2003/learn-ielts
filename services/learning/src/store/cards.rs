//! Cards, their memories, sentences and field history. Every query carries `user_id`. A card is a
//! word or a collocation: the calls about one card or about the list of cards see words only.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::vocab::card::{Content, Field, Origin, Source};
use crate::vocab::{Memory, headword_key, meaning_key};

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
    pub origin: Origin,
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
    let meaning = meaning_key(
        card.sense_id,
        card.pos.as_deref(),
        card.meaning_en.as_deref(),
        card.meaning_vi.as_deref(),
    );
    insert_with_key(tx, card, &meaning, now).await
}

/// The same for a card whose meaning key is already known: the one of a list item.
pub async fn insert_with_key(
    tx: &mut Transaction<'_, Postgres>,
    card: &NewCard,
    meaning: &str,
    now: OffsetDateTime,
) -> Result<Inserted, StoreError> {
    let word = headword_key(&card.headword);
    // The unique index makes a second call wait for the first and then insert nothing.
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO cards (id, user_id, headword, headword_key, meaning_key, sense_id, pos, \
         ipa_uk, ipa_us, meaning_vi, meaning_en, word_family, topic, cefr, note, needs_check, \
         created_at, updated_at, origin) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, \
         $17, $18) \
         ON CONFLICT (user_id, headword_key, meaning_key) WHERE deleted_at IS NULL \
         DO NOTHING RETURNING id",
    )
    .bind(card.id)
    .bind(card.user_id)
    .bind(card.headword.trim())
    .bind(&word)
    .bind(meaning)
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
    .bind(card.origin.as_str())
    .fetch_optional(&mut **tx)
    .await?;

    let Some(id) = created else {
        let existing = sqlx::query_scalar(
            "SELECT id FROM cards WHERE user_id = $1 AND headword_key = $2 \
             AND meaning_key = $3 AND deleted_at IS NULL",
        )
        .bind(card.user_id)
        .bind(&word)
        .bind(meaning)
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

#[derive(Debug, Clone)]
pub struct CardRow {
    pub id: Uuid,
    pub headword: String,
    pub headword_key: String,
    pub content: Content,
    pub state: String,
    pub needs_check: bool,
    pub autofill: String,
    pub origin: Origin,
    pub cambridge_checked_at: Option<OffsetDateTime>,
    pub revision: i32,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub deleted_at: Option<OffsetDateTime>,
}

macro_rules! card_columns {
    () => {
        "c.id, c.headword, c.headword_key, c.pos, c.ipa_uk, c.ipa_us, c.meaning_vi, \
         c.meaning_en, c.word_family, c.paraphrases, c.collocations, c.topic, c.cefr, c.note, \
         c.state, c.needs_check, c.autofill, c.origin, c.cambridge_checked_at, c.revision, \
         c.created_at, c.updated_at, c.deleted_at"
    };
}

fn card_of(row: &PgRow) -> Result<CardRow, StoreError> {
    let list = |column: &str| -> Result<Vec<String>, StoreError> {
        Ok(row.try_get::<Json<Vec<String>>, _>(column)?.0)
    };
    let origin: String = row.try_get("origin")?;
    Ok(CardRow {
        id: row.try_get("id")?,
        headword: row.try_get("headword")?,
        headword_key: row.try_get("headword_key")?,
        content: Content {
            pos: row.try_get("pos")?,
            ipa_uk: row.try_get("ipa_uk")?,
            ipa_us: row.try_get("ipa_us")?,
            meaning_vi: row.try_get("meaning_vi")?,
            meaning_en: row.try_get("meaning_en")?,
            word_family: list("word_family")?,
            paraphrases: list("paraphrases")?,
            collocations: list("collocations")?,
            topic: row.try_get("topic")?,
            cefr: row.try_get("cefr")?,
            note: row.try_get("note")?,
        },
        state: row.try_get("state")?,
        needs_check: row.try_get("needs_check")?,
        autofill: row.try_get("autofill")?,
        origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
        cambridge_checked_at: row.try_get("cambridge_checked_at")?,
        revision: row.try_get("revision")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        deleted_at: row.try_get("deleted_at")?,
    })
}

/// The learner's word card, deleted or not.
pub async fn find(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<Option<CardRow>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        card_columns!(),
        " FROM cards c WHERE c.user_id = $1 AND c.id = $2 AND c.kind = 'word'"
    ))
    .bind(user_id)
    .bind(card_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(card_of).transpose()
}

/// These cards of the learner that are not deleted.
pub async fn by_ids(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, CardRow>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        card_columns!(),
        " FROM cards c WHERE c.user_id = $1 AND c.id = ANY($2) AND c.deleted_at IS NULL"
    ))
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| card_of(row).map(|card| (card.id, card)))
        .collect()
}

/// The same, with the row locked until the transaction ends.
pub async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<Option<CardRow>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        card_columns!(),
        " FROM cards c WHERE c.user_id = $1 AND c.id = $2 AND c.kind = 'word' FOR UPDATE"
    ))
    .bind(user_id)
    .bind(card_id)
    .fetch_optional(&mut **tx)
    .await?;
    row.as_ref().map(card_of).transpose()
}

/// The oldest live word card of the learner for this word, whatever its meaning, locked.
pub async fn lock_word(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    word_key: &str,
) -> Result<Option<CardRow>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        card_columns!(),
        " FROM cards c WHERE c.user_id = $1 AND c.headword_key = $2 AND c.kind = 'word' \
         AND c.deleted_at IS NULL ORDER BY c.created_at, c.id LIMIT 1 FOR UPDATE"
    ))
    .bind(user_id)
    .bind(word_key)
    .fetch_optional(&mut **tx)
    .await?;
    row.as_ref().map(card_of).transpose()
}

/// Which of these word keys the learner has a live word card for.
pub async fn held_words(
    conn: &mut PgConnection,
    user_id: Uuid,
    word_keys: &[String],
) -> Result<HashSet<String>, StoreError> {
    let found: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT headword_key FROM cards WHERE user_id = $1 AND headword_key = ANY($2) \
         AND kind = 'word' AND deleted_at IS NULL",
    )
    .bind(user_id)
    .bind(word_keys)
    .fetch_all(conn)
    .await?;
    Ok(found.into_iter().collect())
}

/// The learner's live word card of each of these word keys that has one.
pub async fn word_cards(
    conn: &mut PgConnection,
    user_id: Uuid,
    word_keys: &[String],
) -> Result<HashMap<String, Uuid>, StoreError> {
    let found: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT ON (headword_key) headword_key, id FROM cards \
         WHERE user_id = $1 AND headword_key = ANY($2) AND kind = 'word' AND deleted_at IS NULL \
         ORDER BY headword_key, created_at, id",
    )
    .bind(user_id)
    .bind(word_keys)
    .fetch_all(conn)
    .await?;
    Ok(found.into_iter().collect())
}

/// Puts the reviewed `read` and `listen` memories of the card in today's queue. No review is
/// written: the next one plans the card again from the whole log.
pub async fn make_due(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE card_memories SET due_at = $3 WHERE user_id = $1 AND card_id = $2 \
         AND memory IN ('read', 'listen') AND reps > 0 AND due_at > $3",
    )
    .bind(user_id)
    .bind(card_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Debug, Default)]
pub struct Filter {
    /// Part of the headword key.
    pub contains: Option<String>,
    pub state: Option<String>,
    pub needs_check: Option<bool>,
    pub deck_id: Option<Uuid>,
    /// Only cards older than this `(created_at, id)`.
    pub after: Option<(OffsetDateTime, Uuid)>,
}

/// Live word cards, newest first.
pub async fn list(
    conn: &mut PgConnection,
    user_id: Uuid,
    filter: &Filter,
    limit: usize,
) -> Result<Vec<CardRow>, StoreError> {
    let pattern = filter.contains.as_ref().map(|part| {
        let escaped = part
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    let rows = sqlx::query(concat!(
        "SELECT ",
        card_columns!(),
        " FROM cards c WHERE c.user_id = $1 AND c.deleted_at IS NULL \
         AND c.kind = 'word' AND ($2::text IS NULL OR c.headword_key LIKE $2) \
         AND ($3::text IS NULL OR c.state = $3) \
         AND ($4::boolean IS NULL OR c.needs_check = $4) \
         AND ($5::uuid IS NULL OR EXISTS (SELECT 1 FROM deck_items i \
         JOIN decks d ON d.id = i.deck_id WHERE d.id = $5 AND d.user_id = $1 \
         AND d.deleted_at IS NULL AND i.card_id = c.id)) \
         AND ($6::timestamptz IS NULL OR (c.created_at, c.id) < ($6, $7)) \
         ORDER BY c.created_at DESC, c.id DESC LIMIT $8"
    ))
    .bind(user_id)
    .bind(pattern)
    .bind(&filter.state)
    .bind(filter.needs_check)
    .bind(filter.deck_id)
    .bind(filter.after.map(|(created_at, _)| created_at))
    .bind(filter.after.map(|(_, id)| id))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(conn)
    .await?;
    rows.iter().map(card_of).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryRow {
    pub memory: Memory,
    pub enabled: bool,
    pub stability: Option<f32>,
    pub due_at: Option<OffsetDateTime>,
    pub scheduled_due_at: Option<OffsetDateTime>,
    pub reps: i32,
    pub lapses: i32,
}

/// The memories of these cards, each card's in the order read, listen, use.
pub async fn memories_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<MemoryRow>>, StoreError> {
    let rows = sqlx::query(
        "SELECT card_id, memory, enabled, stability, due_at, scheduled_due_at, reps, lapses \
         FROM card_memories WHERE user_id = $1 AND card_id = ANY($2)",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    let mut memories: HashMap<Uuid, Vec<MemoryRow>> = HashMap::new();
    for row in rows {
        let memory: String = row.try_get("memory")?;
        memories
            .entry(row.try_get("card_id")?)
            .or_default()
            .push(MemoryRow {
                memory: Memory::parse(&memory).ok_or(StoreError::Corrupt)?,
                enabled: row.try_get("enabled")?,
                stability: row.try_get("stability")?,
                due_at: row.try_get("due_at")?,
                scheduled_due_at: row.try_get("scheduled_due_at")?,
                reps: row.try_get("reps")?,
                lapses: row.try_get("lapses")?,
            });
    }
    for of_card in memories.values_mut() {
        of_card.sort_by_key(|row| row.memory);
    }
    Ok(memories)
}

/// Switches the "use" memory; whether that changed anything.
pub async fn set_use_memory(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    enabled: bool,
) -> Result<bool, StoreError> {
    let changed = sqlx::query(
        "UPDATE card_memories SET enabled = $3 \
         WHERE user_id = $1 AND card_id = $2 AND memory = 'use' AND enabled <> $3",
    )
    .bind(user_id)
    .bind(card_id)
    .bind(enabled)
    .execute(&mut **tx)
    .await?;
    Ok(changed.rows_affected() > 0)
}

#[derive(Debug, Clone)]
pub struct ContextRow {
    pub id: Uuid,
    pub sentence: String,
    pub source_kind: String,
    pub section_id: Option<Uuid>,
    pub attempt_id: Option<Uuid>,
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
    pub created_at: OffsetDateTime,
}

/// The sentences of these cards, oldest first.
pub async fn contexts_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<ContextRow>>, StoreError> {
    let rows = sqlx::query(
        "SELECT card_id, id, sentence, source_kind, section_id, attempt_id, start_ms, end_ms, \
         created_at FROM card_contexts WHERE user_id = $1 AND card_id = ANY($2) \
         ORDER BY created_at, id",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    let mut contexts: HashMap<Uuid, Vec<ContextRow>> = HashMap::new();
    for row in rows {
        contexts
            .entry(row.try_get("card_id")?)
            .or_default()
            .push(ContextRow {
                id: row.try_get("id")?,
                sentence: row.try_get("sentence")?,
                source_kind: row.try_get("source_kind")?,
                section_id: row.try_get("section_id")?,
                attempt_id: row.try_get("attempt_id")?,
                start_ms: row.try_get("start_ms")?,
                end_ms: row.try_get("end_ms")?,
                created_at: row.try_get("created_at")?,
            });
    }
    Ok(contexts)
}

/// A sentence to keep with a card. The id and time are given by the caller.
#[derive(Debug, Clone)]
pub struct NewContext {
    pub id: Uuid,
    pub sentence: String,
    pub source_kind: Origin,
    pub section_id: Option<Uuid>,
    pub attempt_id: Option<Uuid>,
    /// Start and end inside the recording.
    pub times: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    Added,
    /// The card already has this sentence.
    Known,
    /// The card has as many sentences as it may.
    Full,
}

/// The caller holds the lock on the card.
pub async fn add_context(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    context: &NewContext,
    limit: i64,
    now: OffsetDateTime,
) -> Result<Added, StoreError> {
    let hash = sha256(&headword_key(&context.sentence));
    let (total, known): (i64, bool) = sqlx::query_as(
        "SELECT count(*), COALESCE(bool_or(sentence_hash = $3), false) FROM card_contexts \
         WHERE user_id = $1 AND card_id = $2",
    )
    .bind(user_id)
    .bind(card_id)
    .bind(&hash)
    .fetch_one(&mut **tx)
    .await?;
    if known {
        return Ok(Added::Known);
    }
    if total >= limit {
        return Ok(Added::Full);
    }
    sqlx::query(
        "INSERT INTO card_contexts (id, user_id, card_id, sentence, sentence_hash, source_kind, \
         section_id, attempt_id, start_ms, end_ms, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(context.id)
    .bind(user_id)
    .bind(card_id)
    .bind(&context.sentence)
    .bind(&hash)
    .bind(context.source_kind.as_str())
    .bind(context.section_id)
    .bind(context.attempt_id)
    .bind(context.times.map(|(start, _)| start))
    .bind(context.times.map(|(_, end)| end))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(Added::Added)
}

fn sha256(text: &str) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes()).to_vec()
}

/// Where a field's value came from, and the version before its last change.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldRow {
    pub source: Source,
    pub revision: i32,
    /// `{"value": …, "source": …}`.
    pub previous: Option<Value>,
}

pub async fn fields_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<BTreeMap<Field, FieldRow>, StoreError> {
    Ok(fields_of_cards(conn, user_id, &[card_id])
        .await?
        .remove(&card_id)
        .unwrap_or_default())
}

/// The field history of these cards.
pub async fn fields_of_cards(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, BTreeMap<Field, FieldRow>>, StoreError> {
    let rows = sqlx::query(
        "SELECT card_id, field, source, revision, previous FROM card_fields \
         WHERE user_id = $1 AND card_id = ANY($2)",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    let mut found: HashMap<Uuid, BTreeMap<Field, FieldRow>> = HashMap::new();
    for row in rows {
        let field: String = row.try_get("field")?;
        let source: String = row.try_get("source")?;
        found.entry(row.try_get("card_id")?).or_default().insert(
            Field::parse(&field).ok_or(StoreError::Corrupt)?,
            FieldRow {
                source: Source::parse(&source).ok_or(StoreError::Corrupt)?,
                revision: row.try_get("revision")?,
                previous: row.try_get("previous")?,
            },
        );
    }
    Ok(found)
}

pub async fn put_field(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    field: Field,
    row: &FieldRow,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO card_fields (card_id, user_id, field, source, revision, previous) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (card_id, field) DO UPDATE \
         SET source = excluded.source, revision = excluded.revision, \
         previous = excluded.previous WHERE card_fields.user_id = excluded.user_id",
    )
    .bind(card_id)
    .bind(user_id)
    .bind(field.as_str())
    .bind(row.source.as_str())
    .bind(row.revision)
    .bind(&row.previous)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Writes the editable values. The keys of the word and its meaning stay as they were.
pub async fn save_content(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    content: &Content,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE cards SET pos = $3, ipa_uk = $4, ipa_us = $5, meaning_vi = $6, meaning_en = $7, \
         word_family = $8, paraphrases = $9, collocations = $10, topic = $11, cefr = $12, \
         note = $13, updated_at = $14 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(card_id)
    .bind(&content.pos)
    .bind(&content.ipa_uk)
    .bind(&content.ipa_us)
    .bind(&content.meaning_vi)
    .bind(&content.meaning_en)
    .bind(Json(&content.word_family))
    .bind(Json(&content.paraphrases))
    .bind(Json(&content.collocations))
    .bind(&content.topic)
    .bind(&content.cefr)
    .bind(&content.note)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Marks a change of the card that other devices must see.
pub async fn bump(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE cards SET revision = revision + 1, updated_at = $3 \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(card_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn set_state(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    state: &str,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE cards SET state = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(card_id)
        .bind(state)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn set_verified(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    checked_at: Option<OffsetDateTime>,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE cards SET cambridge_checked_at = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(card_id)
        .bind(checked_at)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Hides a card or brings it back. `Ok(false)`: another live card has this word and meaning.
pub async fn set_deleted(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    deleted_at: Option<OffsetDateTime>,
) -> Result<bool, StoreError> {
    let written = sqlx::query("UPDATE cards SET deleted_at = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(card_id)
        .bind(deleted_at)
        .execute(&mut **tx)
        .await;
    match written {
        Ok(_) => Ok(true),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Whether this is a live word list of the learner; it stays locked until the transaction ends,
/// so two cards cannot take the same place in it.
pub async fn lock_deck(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
) -> Result<bool, StoreError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM decks WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(deck_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(found.is_some())
}

/// Puts the card at the end of a list the caller has locked. A list that has the word and
/// meaning keeps one item, now pointing at this card.
pub async fn add_to_deck(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    card_id: Uuid,
    item_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO deck_items (id, deck_id, user_id, position, headword, headword_key, \
         meaning_key, pos, meaning_vi, meaning_en, sense_id, card_id) \
         SELECT $1, $2, $3, \
         COALESCE((SELECT max(position) FROM deck_items WHERE deck_id = $2), 0) + 1, \
         c.headword, c.headword_key, c.meaning_key, c.pos, c.meaning_vi, c.meaning_en, \
         c.sense_id, c.id FROM cards c WHERE c.id = $4 AND c.user_id = $3 \
         ON CONFLICT (deck_id, headword_key, meaning_key) DO UPDATE \
         SET card_id = excluded.card_id",
    )
    .bind(item_id)
    .bind(deck_id)
    .bind(user_id)
    .bind(card_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
