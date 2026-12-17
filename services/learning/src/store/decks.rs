//! Word lists and their items. A list is the learner's (`user_id`) or the system's (no user).
//! Every query that can see a learner's list carries `user_id`. An item never tells whose card it
//! was made from: the caller's card is found by the word and its meaning.

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckRow {
    pub id: Uuid,
    pub system: bool,
    pub title: String,
    pub visibility: String,
    pub word_count: i64,
    /// Items the caller has a live card for.
    pub in_my_cards_count: i64,
}

/// The counts are part of the statement, so a page of lists costs one query. `$1` is the caller.
macro_rules! deck_select {
    ($rest:literal) => {
        concat!(
            "SELECT d.id, d.kind = 'system' AS system, d.title, d.visibility, \
             (SELECT count(*) FROM deck_items i WHERE i.deck_id = d.id) AS word_count, \
             (SELECT count(*) FROM deck_items i WHERE i.deck_id = d.id AND EXISTS \
              (SELECT 1 FROM cards c WHERE c.user_id = $1 AND c.deleted_at IS NULL \
               AND c.headword_key = i.headword_key AND c.meaning_key = i.meaning_key)) \
             AS in_my_cards_count \
             FROM decks d WHERE d.deleted_at IS NULL AND (d.user_id = $1 OR d.kind = 'system') ",
            $rest
        )
    };
}

fn deck_of(row: &PgRow) -> Result<DeckRow, StoreError> {
    Ok(DeckRow {
        id: row.try_get("id")?,
        system: row.try_get("system")?,
        title: row.try_get("title")?,
        visibility: row.try_get("visibility")?,
        word_count: row.try_get("word_count")?,
        in_my_cards_count: row.try_get("in_my_cards_count")?,
    })
}

/// The learner's lists, then the system's, each by title.
pub async fn list(
    conn: &mut PgConnection,
    user_id: Uuid,
    after: Option<(bool, &str, Uuid)>,
    limit: i64,
) -> Result<Vec<DeckRow>, StoreError> {
    let rows = sqlx::query(deck_select!(
        "AND ($2::boolean IS NULL OR (d.kind = 'system', d.title, d.id) > ($2, $3, $4)) \
         ORDER BY d.kind = 'system', d.title, d.id LIMIT $5"
    ))
    .bind(user_id)
    .bind(after.map(|(system, ..)| system))
    .bind(after.map(|(_, title, _)| title))
    .bind(after.map(|(.., id)| id))
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter().map(deck_of).collect()
}

/// A live list the caller may see.
pub async fn find(
    conn: &mut PgConnection,
    user_id: Uuid,
    deck_id: Uuid,
) -> Result<Option<DeckRow>, StoreError> {
    let row = sqlx::query(deck_select!("AND d.id = $2"))
        .bind(user_id)
        .bind(deck_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(deck_of).transpose()
}

/// One learner makes lists one at a time, so the limit on them holds.
pub async fn lock_owner(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<i64, StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.decks'), hashtext($1))")
        .bind(user_id.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM decks WHERE user_id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await?,
    )
}

pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    title: &str,
    visibility: &str,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO decks (id, user_id, kind, title, visibility, created_at, updated_at) \
         VALUES ($1, $2, 'user', $3, $4, $5, $5)",
    )
    .bind(deck_id)
    .bind(user_id)
    .bind(title)
    .bind(visibility)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Changes what is given of the learner's list.
pub async fn update(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    title: Option<&str>,
    visibility: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE decks SET title = COALESCE($3, title), visibility = COALESCE($4, visibility), \
         updated_at = $5 WHERE id = $1 AND user_id = $2",
    )
    .bind(deck_id)
    .bind(user_id)
    .bind(title)
    .bind(visibility)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn soft_delete(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE decks SET deleted_at = $3 WHERE id = $1 AND user_id = $2")
        .bind(deck_id)
        .bind(user_id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// An item of a list, with the caller's card for its word and meaning.
#[derive(Debug, Clone)]
pub struct ItemRow {
    pub id: Uuid,
    pub position: i32,
    pub headword: String,
    pub headword_key: String,
    pub meaning_key: String,
    pub pos: Option<String>,
    pub meaning_vi: Option<String>,
    pub meaning_en: Option<String>,
    pub sense_id: Option<Uuid>,
    pub card_id: Option<Uuid>,
}

macro_rules! item_select {
    ($rest:literal) => {
        concat!(
            "SELECT i.id, i.position, i.headword, i.headword_key, i.meaning_key, i.pos, \
             i.meaning_vi, i.meaning_en, i.sense_id, c.id AS card_id \
             FROM deck_items i LEFT JOIN cards c ON c.user_id = $1 AND c.deleted_at IS NULL \
             AND c.headword_key = i.headword_key AND c.meaning_key = i.meaning_key \
             WHERE i.deck_id = $2 ",
            $rest
        )
    };
}

fn item_of(row: &PgRow) -> Result<ItemRow, StoreError> {
    Ok(ItemRow {
        id: row.try_get("id")?,
        position: row.try_get("position")?,
        headword: row.try_get("headword")?,
        headword_key: row.try_get("headword_key")?,
        meaning_key: row.try_get("meaning_key")?,
        pos: row.try_get("pos")?,
        meaning_vi: row.try_get("meaning_vi")?,
        meaning_en: row.try_get("meaning_en")?,
        sense_id: row.try_get("sense_id")?,
        card_id: row.try_get("card_id")?,
    })
}

/// A page of a list the caller may see (checked by the caller of this function).
pub async fn items_page(
    conn: &mut PgConnection,
    user_id: Uuid,
    deck_id: Uuid,
    after: Option<(i32, Uuid)>,
    limit: i64,
) -> Result<Vec<ItemRow>, StoreError> {
    let rows = sqlx::query(item_select!(
        "AND ($3::integer IS NULL OR (i.position, i.id) > ($3, $4)) \
         ORDER BY i.position, i.id LIMIT $5"
    ))
    .bind(user_id)
    .bind(deck_id)
    .bind(after.map(|(position, _)| position))
    .bind(after.map(|(_, id)| id))
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter().map(item_of).collect()
}

/// The asked items of the list, or all of them, in their order.
pub async fn items(
    conn: &mut PgConnection,
    user_id: Uuid,
    deck_id: Uuid,
    only: Option<&[Uuid]>,
) -> Result<Vec<ItemRow>, StoreError> {
    let rows = sqlx::query(item_select!(
        "AND ($3::uuid[] IS NULL OR i.id = ANY($3)) ORDER BY i.position, i.id"
    ))
    .bind(user_id)
    .bind(deck_id)
    .bind(only)
    .fetch_all(conn)
    .await?;
    rows.iter().map(item_of).collect()
}

/// Points items of the learner's own list at the cards made from them.
pub async fn set_item_cards(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    links: &[(Uuid, Uuid)],
) -> Result<(), StoreError> {
    let (item_ids, card_ids): (Vec<Uuid>, Vec<Uuid>) = links.iter().copied().unzip();
    sqlx::query(
        "UPDATE deck_items i SET card_id = l.card_id \
         FROM UNNEST($3::uuid[], $4::uuid[]) AS l (item_id, card_id) \
         WHERE i.id = l.item_id AND i.deck_id = $1 AND i.user_id = $2",
    )
    .bind(deck_id)
    .bind(user_id)
    .bind(item_ids)
    .bind(card_ids)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// How many of these ids are live word cards of the learner.
pub async fn owned_words(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<i64, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM cards WHERE user_id = $1 AND id = ANY($2) \
         AND deleted_at IS NULL AND kind = 'word'",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_one(&mut **tx)
    .await?)
}

/// Puts these cards of the learner at the end of their list, in the given order. A word and
/// meaning the list already has keeps its place and now points at this card. The caller has
/// locked the list and checked the cards.
pub async fn add_cards(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    cards: &[(Uuid, Uuid)],
) -> Result<(), StoreError> {
    let (card_ids, item_ids): (Vec<Uuid>, Vec<Uuid>) = cards.iter().copied().unzip();
    sqlx::query(
        "INSERT INTO deck_items (id, deck_id, user_id, position, headword, headword_key, \
         meaning_key, pos, meaning_vi, meaning_en, sense_id, card_id) \
         SELECT l.item_id, $1, $2, \
         COALESCE((SELECT max(position) FROM deck_items WHERE deck_id = $1), 0) + l.place::int, \
         c.headword, c.headword_key, c.meaning_key, c.pos, c.meaning_vi, c.meaning_en, \
         c.sense_id, c.id \
         FROM UNNEST($3::uuid[], $4::uuid[]) WITH ORDINALITY AS l (card_id, item_id, place) \
         JOIN cards c ON c.id = l.card_id AND c.user_id = $2 \
         ON CONFLICT (deck_id, headword_key, meaning_key) DO UPDATE \
         SET card_id = excluded.card_id",
    )
    .bind(deck_id)
    .bind(user_id)
    .bind(card_ids)
    .bind(item_ids)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Removes these items of the learner's list; other ids are ignored.
pub async fn remove_items(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
    item_ids: &[Uuid],
) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM deck_items WHERE deck_id = $1 AND user_id = $2 AND id = ANY($3)")
        .bind(deck_id)
        .bind(user_id)
        .bind(item_ids)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn item_count(
    tx: &mut Transaction<'_, Postgres>,
    deck_id: Uuid,
) -> Result<i64, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM deck_items WHERE deck_id = $1")
            .bind(deck_id)
            .fetch_one(&mut **tx)
            .await?,
    )
}

/// One word of a system list.
#[derive(Debug, Clone)]
pub struct SystemItem {
    pub id: Uuid,
    pub headword: String,
    pub headword_key: String,
    pub meaning_key: String,
    pub pos: String,
    pub meaning_vi: String,
    pub meaning_en: Option<String>,
    pub sense_id: Uuid,
}

/// Writes a system list with exactly these items, in place when it is already there.
pub async fn put_system_deck(
    tx: &mut Transaction<'_, Postgres>,
    deck_id: Uuid,
    title: &str,
    items: &[SystemItem],
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO decks (id, kind, title, created_at, updated_at) \
         VALUES ($1, 'system', $2, $3, $3) ON CONFLICT (id) DO UPDATE \
         SET title = excluded.title, updated_at = excluded.updated_at, deleted_at = NULL",
    )
    .bind(deck_id)
    .bind(title)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let ids: Vec<Uuid> = items.iter().map(|item| item.id).collect();
    sqlx::query("DELETE FROM deck_items WHERE deck_id = $1 AND NOT (id = ANY($2))")
        .bind(deck_id)
        .bind(&ids)
        .execute(&mut **tx)
        .await?;
    for (position, item) in (1..).zip(items) {
        sqlx::query(
            "INSERT INTO deck_items (id, deck_id, position, headword, headword_key, \
             meaning_key, pos, meaning_vi, meaning_en, sense_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (id) DO UPDATE \
             SET position = excluded.position, headword = excluded.headword, \
             pos = excluded.pos, meaning_vi = excluded.meaning_vi, \
             meaning_en = excluded.meaning_en, sense_id = excluded.sense_id",
        )
        .bind(item.id)
        .bind(deck_id)
        .bind(position)
        .bind(&item.headword)
        .bind(&item.headword_key)
        .bind(&item.meaning_key)
        .bind(&item.pos)
        .bind(&item.meaning_vi)
        .bind(&item.meaning_en)
        .bind(item.sense_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Hides the system lists that are not among `kept`.
pub async fn retire_system_decks(
    tx: &mut Transaction<'_, Postgres>,
    kept: &[Uuid],
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE decks SET deleted_at = $2 \
         WHERE kind = 'system' AND deleted_at IS NULL AND NOT (id = ANY($1))",
    )
    .bind(kept)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
