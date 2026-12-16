//! What the dictionary has for a word, with the other spelling and the lemma of an inflected
//! form. Shared by the lookup and by the making of cards. The words are what the learner is
//! reading or hearing: never logged.

use std::collections::{BTreeSet, HashMap};

use sqlx::PgConnection;

use crate::dictionary::LinkKind;
use crate::dictionary::lookup::{MAX_ENTRIES, Merged, StoredEntry, merge};
use crate::store::StoreError;
use crate::store::dictionary;

/// The spellings and lemmas a word leads to.
#[derive(Default)]
struct Leads {
    spellings: Vec<String>,
    lemmas: Vec<String>,
}

fn leads(links: &[(String, String, LinkKind)]) -> HashMap<&str, Leads> {
    let mut leads: HashMap<&str, Leads> = HashMap::new();
    for (from, to, kind) in links {
        let found = leads.entry(from).or_default();
        match kind {
            LinkKind::Alt => found.spellings.push(to.clone()),
            LinkKind::Form => found.lemmas.push(to.clone()),
        }
    }
    for found in leads.values_mut() {
        let spellings = &found.spellings;
        found.lemmas.retain(|lemma| !spellings.contains(lemma));
    }
    leads
}

/// The entries of each of these headword keys, own ones before those of a lemma, at most
/// `MAX_ENTRIES` each. A constant number of queries however many words are asked. Runs on the
/// caller's connection, so that a caller holding a transaction never waits for a second one.
pub async fn find(
    conn: &mut PgConnection,
    keys: &[String],
) -> Result<HashMap<String, Vec<Merged>>, StoreError> {
    let links = dictionary::links_of(conn, keys).await?;
    let first = leads(&links);
    let lemmas: Vec<String> = first
        .values()
        .flat_map(|found| found.lemmas.iter().cloned())
        .collect();
    // A lemma that is only another spelling (`colour`) leads one step further.
    let links = dictionary::links_of(conn, &lemmas).await?;
    let second = leads(&links);

    let mut all: BTreeSet<String> = keys.iter().cloned().collect();
    for found in first.values() {
        all.extend(found.spellings.iter().chain(&found.lemmas).cloned());
    }
    for found in second.values() {
        all.extend(found.spellings.iter().cloned());
    }
    let all: Vec<String> = all.into_iter().collect();
    let rows = dictionary::entries_of(conn, &all).await?;
    let mut by_word: HashMap<&str, Vec<&StoredEntry>> = HashMap::new();
    for row in &rows {
        by_word.entry(&row.headword_key).or_default().push(row);
    }
    let of = |word: &str| by_word.get(word).cloned().unwrap_or_default();

    let mut answers = HashMap::new();
    for key in keys {
        let none = Leads::default();
        let found = first.get(key.as_str()).unwrap_or(&none);
        let mut own = of(key);
        let other: Vec<&StoredEntry> = found.spellings.iter().flat_map(|w| of(w)).collect();
        // The other spelling's entries are shown under the spelling that was asked.
        let shown_as = (!other.is_empty()).then_some(key.as_str());
        own.extend(other);
        let mut merged = merge(&own, shown_as);
        for lemma in &found.lemmas {
            let mut of_lemma = merge(&of(lemma), None);
            if of_lemma.is_empty()
                && let Some(further) = second.get(lemma.as_str())
            {
                let mut rows = of(lemma);
                rows.extend(further.spellings.iter().flat_map(|w| of(w)));
                of_lemma = merge(&rows, Some(lemma));
            }
            merged.extend(of_lemma);
        }
        merged.truncate(MAX_ENTRIES);
        answers.insert(key.clone(), merged);
    }
    Ok(answers)
}
