//! The system word lists (F07-R17), built from the imported dictionary: for each CEFR level the
//! words of that level that have a Vietnamese meaning, a hundred to a list. Ids are derived from
//! what a list holds, so building again changes the lists in place.

use std::collections::HashSet;

use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::dictionary::{LinkKind, cefr};
use crate::store::decks::{self, SystemItem};
use crate::store::{StoreError, dictionary};
use crate::vocab::{headword_key, meaning_key};
use crate::wordbook;

const WORDS_PER_LIST: usize = 100;
/// Words looked up together.
const LOOKUP_CHUNK: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    pub lists: usize,
    pub words: usize,
}

fn derived_id(parts: &[&str]) -> Uuid {
    let digest = Sha256::digest(parts.join("\0"));
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// A word of one level, before it has its place in a list.
struct Word {
    headword: String,
    key: String,
    pos: &'static str,
    meaning_vi: String,
    meaning_en: Option<String>,
    sense_id: Uuid,
}

/// The words of every level, in the order of `keys`. A level has one entry for a word, and keeps
/// only the usual spelling when it has both.
async fn words_by_level(
    conn: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<Vec<Word>>, StoreError> {
    let mut levels: Vec<Vec<Word>> = cefr::LEVELS.iter().map(|_| Vec::new()).collect();
    for chunk in keys.chunks(LOOKUP_CHUNK) {
        let mut found = wordbook::find(conn, chunk).await?;
        for key in chunk {
            let entries = found.remove(key).unwrap_or_default();
            for (index, level) in cefr::LEVELS.into_iter().enumerate() {
                // Entries of a lemma are under the lemma's own key.
                let own = entries
                    .iter()
                    .map(|merged| &merged.entry)
                    .filter(|entry| headword_key(&entry.headword) == *key);
                let chosen = own
                    .flat_map(|entry| entry.senses.iter().map(move |sense| (entry, sense)))
                    .find(|(_, sense)| sense.cefr == Some(level) && sense.meaning.vi.is_some());
                let Some((entry, sense)) = chosen else {
                    continue;
                };
                let Some(meaning_vi) = sense.meaning.vi.clone() else {
                    continue;
                };
                levels[index].push(Word {
                    headword: entry.headword.clone(),
                    key: key.clone(),
                    pos: entry.pos,
                    meaning_vi,
                    meaning_en: sense.meaning.en.clone(),
                    sense_id: sense.sense_id,
                });
            }
        }
    }
    let usual = dictionary::links_of(conn, keys).await?;
    for words in &mut levels {
        let present: HashSet<String> = words.iter().map(|word| word.key.clone()).collect();
        words.retain(|word| {
            !usual.iter().any(|(from, to, kind)| {
                *kind == LinkKind::Alt && *from == word.key && present.contains(to)
            })
        });
    }
    Ok(levels)
}

/// Writes all the system lists in one transaction and hides the ones no longer needed.
pub async fn build(pool: &PgPool, now: OffsetDateTime) -> Result<Built, StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.system_decks'))")
        .execute(&mut *tx)
        .await?;
    let mut keys = dictionary::leveled_keys(&mut tx).await?;
    keys.sort();
    let levels = words_by_level(&mut tx, &keys).await?;

    let mut kept = Vec::new();
    let mut built = Built { lists: 0, words: 0 };
    for (level, words) in cefr::LEVELS.into_iter().zip(levels) {
        for (number, chunk) in (1..).zip(words.chunks(WORDS_PER_LIST)) {
            let number: u32 = number;
            let list = number.to_string();
            let deck_id = derived_id(&["system-deck", level, &list]);
            let items: Vec<SystemItem> = chunk
                .iter()
                .map(|word| {
                    let meaning = meaning_key(Some(word.sense_id), None, None, None);
                    SystemItem {
                        id: derived_id(&["system-item", level, &list, &word.key, &meaning]),
                        headword: word.headword.clone(),
                        headword_key: word.key.clone(),
                        meaning_key: meaning,
                        pos: word.pos.to_owned(),
                        meaning_vi: word.meaning_vi.clone(),
                        meaning_en: word.meaning_en.clone(),
                        sense_id: word.sense_id,
                    }
                })
                .collect();
            let title = format!("CEFR {level} ({number:02})");
            decks::put_system_deck(&mut tx, deck_id, &title, &items, now).await?;
            kept.push(deck_id);
            built.lists += 1;
            built.words += items.len();
        }
    }
    decks::retire_system_decks(&mut tx, &kept, now).await?;
    tx.commit().await?;
    Ok(built)
}
