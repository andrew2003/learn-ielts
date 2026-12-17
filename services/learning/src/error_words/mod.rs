//! A word the learner got wrong becomes a card, one card for one error (F07-R01, F07-R03,
//! F09-R08). Only a spelling slip or an unknown word whose key is a word makes one. No
//! transaction stays open while `practice` is asked. Keys and sentences are never logged.

use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::app::AppState;
use crate::cards::{self, SaveError};
use crate::practice::{DetailError, Evidence};
use crate::store::StoreError;
use crate::store::cards::NewContext;
use crate::store::error_instances::{self, WordFacts};
use crate::store::error_words::{self as line, Claimed};
use crate::vocab::card::{self, MAX_HEADWORD_CHARS, MAX_SENTENCE_CHARS, Origin};
use crate::vocab::headword_key;
use crate::wordbook;

const BATCH: i64 = 20;
/// How long a claimed row is left alone by other sweeps.
const LEASE: time::Duration = time::Duration::seconds(120);
const BACKOFF_BASE_SECONDS: i64 = 30;
const BACKOFF_MAX_SECONDS: i64 = 3600;
/// After this many failures the card is made without its sentence.
const MAX_TRIES: i32 = 10;
const MAX_WORDS: usize = 3;
const MIN_LETTERS: usize = 2;
const CAUSES: [&str; 2] = ["SPELLING", "UNKNOWN_WORD"];

/// The word a card can be made of: the first accepted answer that is one to three words of
/// letters, without a leading article. A key written all in capitals is lower-cased.
pub fn word_of(accepted: &[String]) -> Option<String> {
    accepted.iter().find_map(|answer| {
        let mut words: Vec<&str> = answer.split_whitespace().collect();
        let article = |word: &&str| ["a", "an", "the"].contains(&word.to_lowercase().as_str());
        if words.first().is_some_and(article) {
            words.remove(0);
        }
        let is_word = |word: &&str| {
            word.chars().any(char::is_alphabetic)
                && word
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '\u{2019}'))
        };
        if !(1..=MAX_WORDS).contains(&words.len()) || !words.iter().all(is_word) {
            return None;
        }
        let word = words.join(" ");
        let letters = word.chars().filter(|c| c.is_alphabetic()).count();
        if letters < MIN_LETTERS || word.chars().count() > MAX_HEADWORD_CHARS {
            return None;
        }
        Some(if word.chars().any(char::is_lowercase) {
            word
        } else {
            word.to_lowercase()
        })
    })
}

fn backoff_seconds(tries: i32) -> i64 {
    let shift = u32::try_from(tries.saturating_sub(1).clamp(0, 10)).unwrap_or(10);
    (BACKOFF_BASE_SECONDS << shift).min(BACKOFF_MAX_SECONDS)
}

#[derive(Debug, thiserror::Error)]
enum SweepError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Save(#[from] SaveError),
}

pub async fn run_once(state: &AppState) {
    let now = state.clock.now();
    let claimed = match line::claim(&state.pool, now, now + LEASE, BATCH).await {
        Ok(claimed) => claimed,
        Err(error) => {
            tracing::warn!(error = %error, "cannot sweep the wrong words");
            return;
        }
    };
    for row in claimed {
        if let Err(error) = make_card(state, &row).await {
            tracing::warn!(error_id = %row.error_id, error = %error, "cannot keep a wrong word");
        }
    }
}

async fn make_card(state: &AppState, claimed: &Claimed) -> Result<(), SweepError> {
    let (facts, word) = {
        let mut conn = state.pool.acquire().await?;
        let facts = error_instances::word_facts(&mut conn, claimed.user_id, claimed.error_id)
            .await?
            .filter(|facts| {
                facts.counted
                    && facts
                        .cause
                        .as_deref()
                        .is_some_and(|cause| CAUSES.contains(&cause))
            });
        match facts.and_then(|facts| word_of(&facts.correct).map(|word| (facts, word))) {
            Some(found) => found,
            None => return Ok(line::finish(&mut conn, claimed, None).await?),
        }
    };
    let evidence = match evidence_of(state, claimed.user_id, &facts).await {
        Ok(evidence) => evidence,
        Err(()) if claimed.tries + 1 >= MAX_TRIES => None,
        Err(()) => {
            let tries = claimed.tries + 1;
            let next_at = state.clock.now() + time::Duration::seconds(backoff_seconds(tries));
            return Ok(line::reschedule(&state.pool, claimed, tries, next_at).await?);
        }
    };
    let context = evidence.and_then(|evidence| {
        context_of(
            state.ids.next_id(),
            facts.section_id,
            facts.attempt_id,
            &evidence,
        )
    });
    let key = headword_key(&word);
    let mut tx = state.pool.begin().await?;
    if !line::lock_pending(&mut tx, claimed).await? {
        return Ok(());
    }
    let entries = wordbook::find(&mut tx, std::slice::from_ref(&key))
        .await?
        .remove(&key)
        .unwrap_or_default();
    let card_id =
        cards::learn_again(state, &mut tx, claimed.user_id, &word, context, &entries).await?;
    line::finish(&mut tx, claimed, Some(card_id)).await?;
    tx.commit().await?;
    Ok(())
}

/// The sentence that held the answer; `None` when there is none any more. `Err` when
/// `practice` cannot say yet.
async fn evidence_of(
    state: &AppState,
    user_id: Uuid,
    facts: &WordFacts,
) -> Result<Option<Evidence>, ()> {
    match state
        .practice
        .attempt_detail(user_id, facts.attempt_id, None)
        .await
    {
        Ok(detail) if detail.user_id == user_id => Ok(detail
            .questions
            .into_iter()
            .find(|question| question.question_id == facts.question_id)
            .and_then(|question| question.evidence)),
        Ok(_) | Err(DetailError::NotFound) => Ok(None),
        Err(DetailError::NotGraded | DetailError::Unavailable) => Err(()),
    }
}

/// The evidence sentence of an attempt as a sentence of a card.
pub fn context_of(
    id: Uuid,
    section_id: Uuid,
    attempt_id: Uuid,
    evidence: &Evidence,
) -> Option<NewContext> {
    let text = card::clean(&evidence.text, true)?;
    let sentence: String = text.chars().take(MAX_SENTENCE_CHARS).collect();
    let times = evidence
        .start_ms
        .zip(evidence.end_ms)
        .filter(|(start, end)| *start >= 0 && end >= start);
    (!sentence.is_empty()).then_some(NewContext {
        id,
        sentence,
        source_kind: Origin::Error,
        section_id: Some(section_id),
        attempt_id: Some(attempt_id),
        times,
    })
}

/// Sweeps every `interval` for as long as the service runs.
pub fn spawn(state: Arc<AppState>, interval: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            run_once(&state).await;
            tokio::time::sleep(interval).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(accepted: &[&str]) -> Option<String> {
        let accepted: Vec<String> = accepted.iter().map(|text| (*text).to_owned()).collect();
        word_of(&accepted)
    }

    #[test]
    fn f07_r01_a_card_is_made_of_a_word_only() {
        assert_eq!(of(&["The  Water-Mill"]), Some("Water-Mill".to_owned()));
        assert_eq!(of(&["MUSEUM"]), Some("museum".to_owned()));
        assert_eq!(of(&["o'clock"]), Some("o'clock".to_owned()));
        assert_eq!(
            of(&["9.30", "half past nine"]),
            Some("half past nine".to_owned())
        );
        for unusable in [
            "",
            "B",
            "the",
            "an A",
            "9.30",
            "£5",
            "- -",
            "one two three four",
        ] {
            assert_eq!(of(&[unusable]), None, "{unusable}");
        }
    }
}
