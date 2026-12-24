//! The recorded sound of word cards (F07-R04, F07-R06). A card asks for it when it is made or
//! about to be seen; a sweep has `ai-media` make it; a read asks for short-lived links, once
//! for the whole reply and never inside a transaction. Without `ai-media` a card is read
//! without sound. Words and links are never logged.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::ai_media::{Accent, AiMediaError, Speech, SpeechJob};
use crate::app::AppState;
use crate::store::StoreError;
use crate::store::card_audio::{self as line, Claimed, Next, Ready};
use crate::store::cards;

const BATCH: i64 = 20;
/// Sounds of one learner being made at once.
const IN_FLIGHT_PER_USER: i64 = 5;
const LEASE: time::Duration = time::Duration::seconds(120);
const NEXT_POLL: time::Duration = time::Duration::seconds(3);
/// When a sound that cannot be had is asked for again.
const AGAIN_AFTER: time::Duration = time::Duration::days(1);
const BACKOFF_BASE_SECONDS: i64 = 30;
const BACKOFF_MAX_SECONDS: i64 = 3600;
const MAX_TRIES: i32 = 10;
/// `ai-media` speaks a single word of at most this length as a word.
const MAX_WORD_CHARS: usize = 40;

#[derive(Debug, Default)]
pub struct Urls {
    pub uk: Option<String>,
    pub us: Option<String>,
}

impl Urls {
    pub fn of(&self, accent: Accent) -> Option<&str> {
        match accent {
            Accent::British => self.uk.as_deref(),
            Accent::American => self.us.as_deref(),
        }
    }
}

/// One call to `ai-media` for every sound of these cards. A card without sound, and every card
/// when `ai-media` cannot answer, is absent.
pub async fn links(
    state: &AppState,
    user_id: Uuid,
    ready: &Ready,
    card_ids: &[Uuid],
) -> HashMap<Uuid, Urls> {
    let audio_ids: Vec<Uuid> = card_ids
        .iter()
        .filter_map(|card_id| ready.get(card_id))
        .flatten()
        .map(|(_, audio_id)| *audio_id)
        .collect();
    if audio_ids.is_empty() {
        return HashMap::new();
    }
    let found = match state.ai_media.audio_links(user_id, &audio_ids).await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(error = %error, "cannot get the sound links");
            return HashMap::new();
        }
    };
    card_ids
        .iter()
        .filter_map(|card_id| {
            let mut urls = Urls::default();
            for (accent, audio_id) in ready.get(card_id)? {
                let url = found.get(audio_id).cloned();
                match accent {
                    Accent::British => urls.uk = url,
                    Accent::American => urls.us = url,
                }
            }
            Some((*card_id, urls))
        })
        .collect()
}

/// `ai-media` takes at most 100 sounds at once: two for each of these many cards.
const CARDS_PER_CALL: usize = 50;

/// The same for any number of cards.
pub async fn links_of_many(
    state: &AppState,
    user_id: Uuid,
    ready: &Ready,
    card_ids: &[Uuid],
) -> HashMap<Uuid, Urls> {
    let with_sound: Vec<Uuid> = card_ids
        .iter()
        .filter(|card_id| ready.contains_key(card_id))
        .copied()
        .collect();
    let mut found = HashMap::new();
    for part in with_sound.chunks(CARDS_PER_CALL) {
        let urls = links(state, user_id, ready, part).await;
        // `ai-media` did not answer: the cards are read without sound.
        if urls.is_empty() {
            break;
        }
        found.extend(urls);
    }
    found
}

/// Puts the links into the `audio_uk_url` and `audio_us_url` of an object of a reply.
pub fn put(object: &mut Value, urls: Option<&Urls>) {
    let Some(urls) = urls else {
        return;
    };
    object["audio_uk_url"] = json!(urls.uk);
    object["audio_us_url"] = json!(urls.us);
}

fn backoff_seconds(tries: i32) -> i64 {
    let shift = u32::try_from(tries.saturating_sub(1).clamp(0, 10)).unwrap_or(10);
    (BACKOFF_BASE_SECONDS << shift).min(BACKOFF_MAX_SECONDS)
}

pub async fn run_once(state: &AppState) {
    if let Err(error) = sweep(state).await {
        tracing::warn!(error = %error, "cannot sweep the card sounds");
    }
}

async fn sweep(state: &AppState) -> Result<(), StoreError> {
    let now = state.clock.now();
    // Sounds already being made first: a finished one makes room for the next.
    for claimed in line::claim_polls(&state.pool, now, now + LEASE, BATCH).await? {
        ask_logged(state, &claimed).await;
    }
    let now = state.clock.now();
    let starts = line::claim_starts(&state.pool, now, now + LEASE, IN_FLIGHT_PER_USER, BATCH);
    for claimed in starts.await? {
        ask_logged(state, &claimed).await;
    }
    Ok(())
}

async fn ask_logged(state: &AppState, claimed: &Claimed) {
    if let Err(error) = ask(state, claimed).await {
        tracing::warn!(card_id = %claimed.card_id, error = %error, "cannot get a card sound");
    }
}

async fn ask(state: &AppState, claimed: &Claimed) -> Result<(), StoreError> {
    let found = {
        let mut conn = state.pool.acquire().await?;
        cards::find(&mut conn, claimed.user_id, claimed.card_id).await?
    };
    let Some(card) = found.filter(|card| card.deleted_at.is_none()) else {
        // Nothing is waited for: the row is taken up again if the card comes back.
        let now = state.clock.now();
        let next = Next::None { at: now };
        return line::keep(&state.pool, claimed, next, now).await;
    };
    let text = card.headword;
    let one_word = !text.contains(char::is_whitespace) && text.chars().count() <= MAX_WORD_CHARS;
    let job = SpeechJob {
        user_id: claimed.user_id,
        unit: if one_word { "word" } else { "sentence" },
        text,
        accent: claimed.accent,
        idempotency_key: state.ids.next_id(),
    };
    let reply = state.ai_media.speak(&job).await;
    let now = state.clock.now();
    let next = next_of(claimed, reply, now);
    line::keep(&state.pool, claimed, next, now).await
}

fn next_of(
    claimed: &Claimed,
    reply: Result<Speech, AiMediaError>,
    now: time::OffsetDateTime,
) -> Next {
    let later = |seconds: i64| now + time::Duration::seconds(seconds);
    match reply {
        Ok(Speech::Ready {
            audio_id,
            fallback: false,
        }) => Next::Ready { audio_id },
        // Another voice is not the British or American sound.
        Ok(Speech::Ready { .. } | Speech::Unusable) => Next::None {
            at: now + AGAIN_AFTER,
        },
        // A new job in place of the one waited for: that one ended without a sound.
        Ok(Speech::Pending { job_id }) if claimed.job_id.is_some_and(|last| last != job_id) => {
            let tries = claimed.tries.saturating_add(1);
            if tries >= MAX_TRIES {
                Next::None {
                    at: now + AGAIN_AFTER,
                }
            } else {
                Next::Again {
                    job_id: Some(job_id),
                    tries,
                    at: later(backoff_seconds(tries)),
                }
            }
        }
        Ok(Speech::Pending { job_id }) => Next::Again {
            job_id: Some(job_id),
            tries: claimed.tries,
            at: now + NEXT_POLL,
        },
        Err(AiMediaError::QuotaExceeded { retry_after }) => Next::Again {
            job_id: claimed.job_id,
            tries: claimed.tries,
            at: later(
                i64::try_from(retry_after.as_secs())
                    .unwrap_or(BACKOFF_MAX_SECONDS)
                    .clamp(1, BACKOFF_MAX_SECONDS),
            ),
        },
        Err(AiMediaError::Unavailable) => {
            let tries = claimed.tries.saturating_add(1);
            Next::Again {
                job_id: claimed.job_id,
                tries,
                at: later(backoff_seconds(tries)),
            }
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
