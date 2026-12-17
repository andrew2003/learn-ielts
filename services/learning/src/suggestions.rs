//! Reads lessons for phrases to suggest (F07-R17, F07-R22): `content` gives the text of a section
//! to its learner, `ai-media` finds word combinations in it, and only those the reference list
//! also has are kept. Sentences and phrases are never logged.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::ai_media::{AiMediaError, CollocationJob, FoundPhrase, PhraseState, SentenceText};
use crate::app::AppState;
use crate::collocation_source::SOURCE;
use crate::content::{ContentError, SectionTranscript};
use crate::store::StoreError;
use crate::store::suggestions::{self as store, Scan, Suggestion};
use crate::vocab::card::MAX_MEANING_CHARS;
use crate::vocab::collocation::{L1Match, Pattern};
use crate::vocab::headword_key;
use crate::vocab::listed::{is_listed, lookup_words};

const BATCH: i64 = 10;
const LEASE: time::Duration = time::Duration::seconds(120);
const NEXT_POLL: time::Duration = time::Duration::seconds(3);
const BACKOFF_BASE_SECONDS: i64 = 30;
const BACKOFF_MAX_SECONDS: i64 = 3600;
const MAX_TRIES: i32 = 10;
/// The limits of one reading.
const MAX_SENTENCES: usize = 100;
const MAX_SENTENCE_CHARS: usize = 500;
const MAX_TOTAL_CHARS: usize = 20_000;
const MAX_PHRASE_CHARS: usize = 100;
const MAX_FOUND: usize = 30;
const NEEDS_CHECK: &str = "NEEDS_CHECK";

enum Outcome {
    /// Nothing more to do for this section.
    Done,
    Poll(Uuid),
    /// Not now; the same job, when there is one.
    Failed(Option<Uuid>),
    Quota(Duration),
}

/// The first sentences of the section that fit one reading.
fn sentences_of(transcript: &SectionTranscript) -> Vec<SentenceText> {
    let mut total = 0;
    transcript
        .sentences
        .iter()
        .filter_map(|sentence| {
            let text = sentence.text.trim();
            let length = text.chars().count();
            (1..=MAX_SENTENCE_CHARS)
                .contains(&length)
                .then_some((sentence.id, text, length))
        })
        .take(MAX_SENTENCES)
        .take_while(|(_, _, length)| {
            total += length;
            total <= MAX_TOTAL_CHARS
        })
        .map(|(id, text, _)| SentenceText {
            id,
            text: text.to_owned(),
        })
        .collect()
}

/// The sentences of the section; `None` when there is nothing to read, now or ever.
async fn read_section(
    state: &AppState,
    scan: &Scan,
) -> Result<Option<Vec<SentenceText>>, ContentError> {
    let reply = state
        .content
        .section_transcript(scan.user_id, scan.section_id, false)
        .await;
    match reply {
        Ok(transcript) => {
            let sentences = sentences_of(&transcript);
            Ok((!sentences.is_empty()).then_some(sentences))
        }
        Err(ContentError::NotFound | ContentError::NoTranscript) => Ok(None),
        Err(ContentError::Unavailable) => Err(ContentError::Unavailable),
    }
}

/// What the model answered, checked again: each item with the sentence it was found in.
fn checked(
    section_id: Uuid,
    sentences: &[SentenceText],
    found: Vec<FoundPhrase>,
) -> Vec<Suggestion> {
    let texts: HashMap<Uuid, &str> = sentences
        .iter()
        .map(|sentence| (sentence.id, sentence.text.as_str()))
        .collect();
    found
        .into_iter()
        .take(MAX_FOUND)
        .filter_map(|item| {
            let phrase = item.phrase.trim().to_owned();
            let meaning_vi = item.meaning_vi.trim().to_owned();
            let evidence = *texts.get(&item.sentence_id)?;
            let fits = (1..=MAX_PHRASE_CHARS).contains(&phrase.chars().count())
                && (1..=MAX_MEANING_CHARS).contains(&meaning_vi.chars().count())
                && Pattern::parse(&item.pattern).is_some()
                && L1Match::parse(&item.l1_match).is_some();
            fits.then(|| Suggestion {
                section_id,
                sentence_id: item.sentence_id,
                phrase,
                pattern: item.pattern,
                meaning_vi,
                l1_match: item.l1_match,
                evidence: evidence.to_owned(),
                flags: item
                    .needs_check
                    .then(|| NEEDS_CHECK.to_owned())
                    .into_iter()
                    .collect(),
            })
        })
        .collect()
}

/// Keeps the listed ones and marks the section read, together.
async fn keep(state: &AppState, scan: &Scan, found: Vec<Suggestion>) -> Result<(), StoreError> {
    let mut tx = state.pool.begin().await?;
    let words = lookup_words(found.iter().map(|item| item.phrase.as_str()));
    let list = store::keys_with(&mut tx, SOURCE, &words).await?;
    let now = state.clock.now();
    for item in found {
        if is_listed(&item.phrase, &list) {
            let key = headword_key(&item.phrase);
            store::add(&mut tx, scan.user_id, &key, &item, now).await?;
        }
    }
    store::finish(&mut tx, scan.user_id, scan.section_id).await?;
    tx.commit().await?;
    Ok(())
}

async fn step(state: &AppState, scan: &Scan) -> Result<Outcome, StoreError> {
    let Some(job_id) = scan.job_id else {
        let sentences = match read_section(state, scan).await {
            Ok(Some(sentences)) => sentences,
            Ok(None) => return Ok(Outcome::Done),
            Err(_) => return Ok(Outcome::Failed(None)),
        };
        let job = CollocationJob {
            user_id: scan.user_id,
            section_id: scan.section_id,
            dedupe_key: format!("collocations:{}:{}", scan.user_id, scan.section_id),
            idempotency_key: state.ids.next_id(),
            sentences,
        };
        return Ok(match state.ai_media.create_collocations(&job).await {
            Ok(job_id) => Outcome::Poll(job_id),
            Err(AiMediaError::QuotaExceeded { retry_after }) => Outcome::Quota(retry_after),
            Err(AiMediaError::Unavailable) => Outcome::Failed(None),
        });
    };
    Ok(match state.ai_media.collocations_result(job_id).await {
        Ok(PhraseState::Pending) => Outcome::Poll(job_id),
        Ok(PhraseState::Failed) => Outcome::Failed(None),
        Ok(PhraseState::Done(found)) if found.is_empty() => Outcome::Done,
        Ok(PhraseState::Done(found)) => {
            // The sentences are not kept while the job runs: they are read again.
            match read_section(state, scan).await {
                Ok(Some(sentences)) => {
                    keep(state, scan, checked(scan.section_id, &sentences, found)).await?;
                    Outcome::Done
                }
                Ok(None) => Outcome::Done,
                Err(_) => Outcome::Failed(Some(job_id)),
            }
        }
        Err(_) => Outcome::Failed(Some(job_id)),
    })
}

async fn work(state: &AppState, scan: &Scan) -> Result<(), StoreError> {
    let outcome = step(state, scan).await?;
    let now = state.clock.now();
    let later = |seconds: i64| now + time::Duration::seconds(seconds);
    match outcome {
        Outcome::Done => {
            let mut conn = state.pool.acquire().await?;
            store::finish(&mut conn, scan.user_id, scan.section_id).await
        }
        Outcome::Poll(job_id) => {
            let at = now + NEXT_POLL;
            store::wait(&state.pool, scan, Some(job_id), scan.tries, at).await
        }
        Outcome::Quota(retry_after) => {
            let seconds = i64::try_from(retry_after.as_secs())
                .unwrap_or(BACKOFF_MAX_SECONDS)
                .clamp(1, BACKOFF_MAX_SECONDS);
            store::wait(&state.pool, scan, None, scan.tries, later(seconds)).await
        }
        Outcome::Failed(job_id) => {
            let tries = scan.tries.saturating_add(1);
            if tries >= MAX_TRIES {
                let mut conn = state.pool.acquire().await?;
                return store::finish(&mut conn, scan.user_id, scan.section_id).await;
            }
            let shift = u32::try_from(tries.saturating_sub(1).clamp(0, 10)).unwrap_or(10);
            let seconds = (BACKOFF_BASE_SECONDS << shift).min(BACKOFF_MAX_SECONDS);
            store::wait(&state.pool, scan, job_id, tries, later(seconds)).await
        }
    }
}

pub async fn run_once(state: &AppState) {
    let now = state.clock.now();
    let scans = match store::claim(&state.pool, now, now + LEASE, BATCH).await {
        Ok(scans) => scans,
        Err(error) => {
            tracing::warn!(error = %error, "cannot take the lessons to read");
            return;
        }
    };
    for scan in scans {
        if let Err(error) = work(state, &scan).await {
            tracing::warn!(error = %error, "cannot read a lesson for phrases");
        }
    }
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
