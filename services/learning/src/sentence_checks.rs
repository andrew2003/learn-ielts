//! Has `ai-media` check the sentences learners write with their phrases (F07-R23). The answer is
//! a model's opinion, shown as such; no step or schedule changes. Without `ai-media` the check
//! waits, then fails. Phrases, sentences and comments are never logged.

use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::ai_media::{AiMediaError, CheckState, Checked, SentenceCheckJob};
use crate::app::AppState;
use crate::store::StoreError;
use crate::store::collocations;
use crate::store::sentence_checks::{self as store, Claimed, Verdict};

const BATCH: i64 = 20;
const LEASE: time::Duration = time::Duration::seconds(120);
const NEXT_POLL: time::Duration = time::Duration::seconds(3);
const BACKOFF_BASE_SECONDS: i64 = 30;
const BACKOFF_MAX_SECONDS: i64 = 3600;
const MAX_TRIES: i32 = 5;
const MAX_REPLY_CHARS: usize = 500;

enum Outcome {
    Said(Verdict),
    GivenUp,
    Poll(Uuid),
    /// Not now; the same job, when there is one.
    Failed(Option<Uuid>),
    Quota(Duration),
}

/// What the model answered, checked again.
fn checked(said: Checked) -> Outcome {
    let fits = |text: &str| text.chars().count() <= MAX_REPLY_CHARS;
    let known = ["correct", "needs_work", "unsure"].contains(&said.verdict.as_str());
    if !known || !fits(&said.comment_vi) || !fits(&said.comment_en) {
        return Outcome::GivenUp;
    }
    Outcome::Said(Verdict {
        verdict: said.verdict,
        comment_vi: said.comment_vi,
        comment_en: said.comment_en,
        suggestion: said.suggestion.filter(|text| fits(text)),
    })
}

async fn step(state: &AppState, claimed: &Claimed) -> Result<Outcome, StoreError> {
    let Some(job_id) = claimed.job_id else {
        let found = {
            let mut conn = state.pool.acquire().await?;
            collocations::find(&mut conn, claimed.user_id, claimed.card_id).await?
        };
        let Some(phrase) = found.filter(|found| found.deleted_at.is_none()) else {
            return Ok(Outcome::GivenUp);
        };
        let job = SentenceCheckJob {
            user_id: claimed.user_id,
            card_id: claimed.card_id,
            dedupe_key: format!("sentence-check:{}:{}", claimed.user_id, claimed.op_id),
            idempotency_key: state.ids.next_id(),
            phrase: phrase.phrase,
            sentence: claimed.sentence.clone(),
        };
        return Ok(match state.ai_media.create_sentence_check(&job).await {
            Ok(job_id) => Outcome::Poll(job_id),
            Err(AiMediaError::QuotaExceeded { retry_after }) => Outcome::Quota(retry_after),
            Err(AiMediaError::Unavailable) => Outcome::Failed(None),
        });
    };
    Ok(match state.ai_media.sentence_check_result(job_id).await {
        Ok(CheckState::Pending) => Outcome::Poll(job_id),
        Ok(CheckState::Failed) => Outcome::Failed(None),
        // Asked twice already: a model with no usable answer is not asked again.
        Ok(CheckState::Done(None)) => Outcome::GivenUp,
        Ok(CheckState::Done(Some(said))) => checked(said),
        Err(_) => Outcome::Failed(Some(job_id)),
    })
}

async fn work(state: &AppState, claimed: &Claimed) -> Result<(), StoreError> {
    let outcome = step(state, claimed).await?;
    let now = state.clock.now();
    let later = |seconds: i64| now + time::Duration::seconds(seconds);
    match outcome {
        Outcome::Said(verdict) => store::finish(&state.pool, claimed, Some(&verdict)).await,
        Outcome::GivenUp => store::finish(&state.pool, claimed, None).await,
        Outcome::Poll(job_id) => {
            let at = now + NEXT_POLL;
            store::wait(&state.pool, claimed, Some(job_id), claimed.tries, at).await
        }
        Outcome::Quota(retry_after) => {
            let seconds = i64::try_from(retry_after.as_secs())
                .unwrap_or(BACKOFF_MAX_SECONDS)
                .clamp(1, BACKOFF_MAX_SECONDS);
            store::wait(&state.pool, claimed, None, claimed.tries, later(seconds)).await
        }
        Outcome::Failed(job_id) => {
            let tries = claimed.tries.saturating_add(1);
            if tries >= MAX_TRIES {
                return store::finish(&state.pool, claimed, None).await;
            }
            let shift = u32::try_from(tries.saturating_sub(1).clamp(0, 10)).unwrap_or(10);
            let seconds = (BACKOFF_BASE_SECONDS << shift).min(BACKOFF_MAX_SECONDS);
            store::wait(&state.pool, claimed, job_id, tries, later(seconds)).await
        }
    }
}

pub async fn run_once(state: &AppState) {
    let now = state.clock.now();
    let due = match store::claim(&state.pool, now, now + LEASE, BATCH).await {
        Ok(due) => due,
        Err(error) => {
            tracing::warn!(error = %error, "cannot take the sentences to check");
            return;
        }
    };
    for claimed in due {
        if let Err(error) = work(state, &claimed).await {
            tracing::warn!(card_id = %claimed.card_id, error = %error, "cannot check a sentence");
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
