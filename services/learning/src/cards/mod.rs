//! Making a card, shared by the quick add and the import of a list (F07-R01), and reading one
//! back. Words, sentences and meanings are the learner's: never logged and never in an event.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::app::AppState;
use crate::dictionary::lookup::{FoundEntry, Merged};
use crate::store::StoreError;
use crate::store::autofill as line;
use crate::store::card_audio;
use crate::store::cards::{self as store, Added, FieldRow, Inserted, NewCard, NewContext};
use crate::vocab::card::{Draft, MAX_CONTEXTS, Origin, prepare, wanted};
use crate::vocab::headword_key;

pub mod view;

/// A card the learner asks for. Texts are already checked and cleaned.
#[derive(Debug, Clone)]
pub struct Request {
    pub headword: String,
    pub draft: Draft,
    pub context: Option<NewContext>,
    pub deck_id: Option<Uuid>,
    pub use_memory: bool,
    pub origin: Origin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    Created(Uuid),
    /// The learner already had this meaning of the word; it took the sentence.
    Merged(Uuid),
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("the sense is not one of the word's")]
    UnknownSense,
    #[error("the word list is not the learner's")]
    DeckNotFound,
    #[error("the card has as many sentences as it may")]
    TooManySentences,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Adds the card, or gives the sentence to the card the learner already has, and puts it in the
/// list. `entries` is what the dictionary has for the word. The caller commits, so that a
/// refusal leaves nothing behind.
pub async fn save(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    request: &Request,
    entries: &[Merged],
) -> Result<Saved, SaveError> {
    save_as(state, tx, user_id, state.ids.next_id(), request, entries).await
}

/// The same, where a new card takes `id`. The caller knows the id is free.
pub async fn save_as(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    id: Uuid,
    request: &Request,
    entries: &[Merged],
) -> Result<Saved, SaveError> {
    let now = state.clock.now();
    if let Some(deck_id) = request.deck_id
        && !store::lock_deck(tx, user_id, deck_id).await?
    {
        return Err(SaveError::DeckNotFound);
    }
    let entries: Vec<&FoundEntry> = entries.iter().map(|merged| &merged.entry).collect();
    let prepared = prepare(&request.draft, &entries).map_err(|_| SaveError::UnknownSense)?;
    let content = &prepared.content;
    let card = NewCard {
        id,
        user_id,
        headword: request.headword.clone(),
        sense_id: prepared.sense_id,
        pos: content.pos.clone(),
        ipa_uk: content.ipa_uk.clone(),
        ipa_us: content.ipa_us.clone(),
        meaning_vi: content.meaning_vi.clone(),
        meaning_en: content.meaning_en.clone(),
        word_family: content.word_family.clone(),
        topic: content.topic.clone(),
        cefr: content.cefr.clone(),
        note: content.note.clone(),
        needs_check: prepared.needs_check,
        use_memory: request.use_memory,
        origin: request.origin,
    };
    let saved = match store::insert_card(tx, &card, now).await? {
        Inserted::Created(card_id) => {
            for (field, source) in &prepared.sources {
                let row = FieldRow {
                    source: *source,
                    revision: 0,
                    previous: None,
                };
                store::put_field(tx, user_id, card_id, *field, &row).await?;
            }
            if let Some(context) = &request.context {
                store::add_context(tx, user_id, card_id, context, MAX_CONTEXTS, now).await?;
            }
            if !wanted(content, &prepared.sources).is_empty() {
                line::request(tx, user_id, card_id, state.ids.next_id(), now).await?;
            }
            // Cards made many at a time wait for their sound until they are about to be seen.
            if !matches!(request.origin, Origin::Import | Origin::Deck) {
                card_audio::request(tx, user_id, &[card_id], now).await?;
            }
            Saved::Created(card_id)
        }
        Inserted::Exists(card_id) => {
            merge_into(tx, user_id, card_id, request, now).await?;
            Saved::Merged(card_id)
        }
    };
    if let Some(deck_id) = request.deck_id {
        let (Saved::Created(card_id) | Saved::Merged(card_id)) = saved;
        store::add_to_deck(tx, user_id, deck_id, card_id, state.ids.next_id()).await?;
    }
    Ok(saved)
}

/// A word the learner got wrong or did not know. The card they already have takes the sentence
/// and is due today, unless they set it aside; else a new card is made.
pub async fn learn_again(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    word: &str,
    context: Option<NewContext>,
    entries: &[Merged],
) -> Result<Uuid, SaveError> {
    let now = state.clock.now();
    if let Some(card) = store::lock_word(tx, user_id, &headword_key(word)).await? {
        if let Some(context) = &context
            && store::add_context(tx, user_id, card.id, context, MAX_CONTEXTS, now).await?
                == Added::Added
        {
            store::bump(tx, user_id, card.id, now).await?;
        }
        if card.state == "active" {
            store::make_due(tx, user_id, card.id, now).await?;
        }
        return Ok(card.id);
    }
    let request = Request {
        headword: word.to_owned(),
        draft: Draft::default(),
        context,
        deck_id: None,
        use_memory: false,
        origin: Origin::Error,
    };
    let (Saved::Created(card_id) | Saved::Merged(card_id)) =
        save(state, tx, user_id, &request, entries).await?;
    Ok(card_id)
}

async fn merge_into(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    request: &Request,
    now: OffsetDateTime,
) -> Result<(), SaveError> {
    store::lock(tx, user_id, card_id).await?;
    let mut changed = false;
    if request.use_memory {
        changed = store::set_use_memory(tx, user_id, card_id, true).await?;
    }
    if let Some(context) = &request.context {
        match store::add_context(tx, user_id, card_id, context, MAX_CONTEXTS, now).await? {
            Added::Added => changed = true,
            Added::Known => {}
            Added::Full => return Err(SaveError::TooManySentences),
        }
    }
    if changed {
        store::bump(tx, user_id, card_id, now).await?;
    }
    Ok(())
}

/// The contract `Card` of a live card; `None` when the learner has none with this id.
pub async fn read(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<Option<Value>, StoreError> {
    let Some(card) = store::find(conn, user_id, card_id).await? else {
        return Ok(None);
    };
    if card.deleted_at.is_some() {
        return Ok(None);
    }
    let memories = store::memories_of(conn, user_id, &[card_id])
        .await?
        .remove(&card_id)
        .unwrap_or_default();
    let contexts = store::contexts_of(conn, user_id, &[card_id])
        .await?
        .remove(&card_id)
        .unwrap_or_default();
    let fields = store::fields_of(conn, user_id, card_id).await?;
    Ok(Some(view::card_json(&card, &memories, &contexts, &fields)))
}

/// The contract `Card` of each of these cards that is live, with a number of queries that does
/// not grow with the cards.
pub async fn read_many(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, Value>, StoreError> {
    let cards = store::by_ids(conn, user_id, card_ids).await?;
    let memories = store::memories_of(conn, user_id, card_ids).await?;
    let contexts = store::contexts_of(conn, user_id, card_ids).await?;
    let fields = store::fields_of_cards(conn, user_id, card_ids).await?;
    let no_fields = BTreeMap::new();
    Ok(cards
        .iter()
        .map(|(id, card)| {
            let card = view::card_json(
                card,
                memories.get(id).map(Vec::as_slice).unwrap_or_default(),
                contexts.get(id).map(Vec::as_slice).unwrap_or_default(),
                fields.get(id).unwrap_or(&no_fields),
            );
            (*id, card)
        })
        .collect())
}

/// Puts a card in line for the background fill, unless it already is.
pub async fn ask_fill(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<(), StoreError> {
    line::request(tx, user_id, card_id, state.ids.next_id(), state.clock.now()).await
}
