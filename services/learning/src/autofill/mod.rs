//! Fills the empty fields of new cards in the background (F07-R01, F07-R07). The word is saved
//! first; one sweep makes the jobs that are due and reads the answers of those already made.
//! Only fields that are still empty and that the learner never wrote are written, with the
//! source `ai`, and no transaction stays open while `ai-media` is asked. Words, sentences and
//! meanings are the learner's: never logged.

use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::ai_media::{AiMediaError, FillJob, FillState, Filled};
use crate::app::AppState;
use crate::store::StoreError;
use crate::store::autofill::{self as line, Claimed};
use crate::store::cards::{self, CardRow, FieldRow};
use crate::vocab::card::{self, Field, Source};

/// Jobs made or read by one sweep.
const BATCH: i64 = 20;
/// Jobs of one learner at `ai-media` at once.
const IN_FLIGHT_PER_USER: i64 = 5;
/// How long a claimed row is left alone by other sweeps; longer than a full batch can take.
const LEASE: time::Duration = time::Duration::seconds(120);
/// How soon a job that still runs is asked about again.
const NEXT_POLL: time::Duration = time::Duration::seconds(3);
const BACKOFF_BASE_SECONDS: i64 = 30;
const BACKOFF_MAX_SECONDS: i64 = 3600;
const MAX_TRIES: i32 = 10;

/// What one sweep did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Jobs made.
    pub started: usize,
    /// Cards that took an answer.
    pub filled: usize,
    /// Cards whose fill ended without one.
    pub failed: usize,
}

/// Seconds to wait after the `tries`-th failure in a row: 30, 60, 120 ... at most one hour.
fn backoff_seconds(tries: i32) -> i64 {
    let shift = u32::try_from(tries.saturating_sub(1).clamp(0, 10)).unwrap_or(10);
    (BACKOFF_BASE_SECONDS << shift).min(BACKOFF_MAX_SECONDS)
}

pub async fn run_once(state: &AppState) -> Report {
    let mut report = Report::default();
    if let Err(error) = sweep(state, &mut report).await {
        tracing::warn!(error = %error, "cannot sweep the cards to fill");
    }
    report
}

async fn sweep(state: &AppState, report: &mut Report) -> Result<(), StoreError> {
    let now = state.clock.now();
    // Answers first: a finished job makes room for the next card of its learner.
    for claimed in line::claim_polls(&state.pool, now, now + LEASE, BATCH).await? {
        if let Err(error) = poll(state, &claimed, report).await {
            tracing::warn!(card_id = %claimed.card_id, error = %error, "cannot fill a card");
        }
    }
    let now = state.clock.now();
    let starts = line::claim_starts(&state.pool, now, now + LEASE, IN_FLIGHT_PER_USER, BATCH);
    for claimed in starts.await? {
        if let Err(error) = start(state, &claimed, report).await {
            tracing::warn!(card_id = %claimed.card_id, error = %error, "cannot fill a card");
        }
    }
    Ok(())
}

/// Ends a request without writing a value.
async fn end(state: &AppState, claimed: &Claimed, shown: &str) -> Result<bool, StoreError> {
    let mut tx = state.pool.begin().await?;
    cards::lock(&mut tx, claimed.user_id, claimed.card_id).await?;
    let ended = line::finish(&mut tx, claimed, shown).await?;
    tx.commit().await?;
    Ok(ended)
}

/// Waits and tries again, or gives up after too many failures.
async fn put_off(
    state: &AppState,
    claimed: &Claimed,
    error: AiMediaError,
    report: &mut Report,
) -> Result<(), StoreError> {
    let now = state.clock.now();
    let (attempts, wait) = match error {
        // Out of quota is not a failure of this card.
        AiMediaError::QuotaExceeded { retry_after } => (claimed.attempts, seconds(retry_after)),
        AiMediaError::Unavailable => {
            let tries = claimed.attempts.saturating_add(1);
            (tries, time::Duration::seconds(backoff_seconds(tries)))
        }
    };
    if attempts >= MAX_TRIES {
        report.failed += usize::from(end(state, claimed, "failed").await?);
        return Ok(());
    }
    line::reschedule(&state.pool, claimed, claimed.job_id, attempts, now + wait).await
}

fn seconds(duration: Duration) -> time::Duration {
    let seconds = i64::try_from(duration.as_secs()).unwrap_or(BACKOFF_MAX_SECONDS);
    time::Duration::seconds(seconds.clamp(1, BACKOFF_MAX_SECONDS))
}

/// The job for what the card still lacks; `None` when it lacks nothing or is gone.
async fn job_for(state: &AppState, claimed: &Claimed) -> Result<Option<FillJob>, StoreError> {
    let (user_id, card_id) = (claimed.user_id, claimed.card_id);
    let mut conn = state.pool.acquire().await?;
    let Some(found) = cards::find(&mut conn, user_id, card_id).await? else {
        return Ok(None);
    };
    if found.deleted_at.is_some() {
        return Ok(None);
    }
    let want = wanted(
        &found,
        &cards::fields_of(&mut conn, user_id, card_id).await?,
    );
    if want.is_empty() {
        return Ok(None);
    }
    let context = cards::contexts_of(&mut conn, user_id, &[card_id])
        .await?
        .remove(&card_id)
        .and_then(|sentences| sentences.into_iter().next())
        .map(|context| context.sentence);
    Ok(Some(FillJob {
        user_id,
        card_id,
        dedupe_key: format!("vocab.autofill:{user_id}:{card_id}:{}", claimed.request_id),
        idempotency_key: state.ids.next_id(),
        word: found.headword,
        pos: found.content.pos,
        context,
        meaning_en: found.content.meaning_en,
        meaning_vi: found.content.meaning_vi,
        want: want.into_iter().map(Field::as_str).collect(),
    }))
}

fn wanted(found: &CardRow, fields: &std::collections::BTreeMap<Field, FieldRow>) -> Vec<Field> {
    let sources = fields
        .iter()
        .map(|(field, row)| (*field, row.source))
        .collect();
    card::wanted(&found.content, &sources)
}

async fn start(state: &AppState, claimed: &Claimed, report: &mut Report) -> Result<(), StoreError> {
    let Some(job) = job_for(state, claimed).await? else {
        end(state, claimed, "idle").await?;
        return Ok(());
    };
    match state.ai_media.create_fill(&job).await {
        Ok(job_id) => {
            report.started += 1;
            let next_at = state.clock.now() + NEXT_POLL;
            line::reschedule(&state.pool, claimed, Some(job_id), 0, next_at).await
        }
        Err(error) => put_off(state, claimed, error, report).await,
    }
}

async fn poll(state: &AppState, claimed: &Claimed, report: &mut Report) -> Result<(), StoreError> {
    let Some(job_id) = claimed.job_id else {
        return Ok(());
    };
    match state.ai_media.fill_result(job_id).await {
        Ok(FillState::Pending) => {
            let next_at = state.clock.now() + NEXT_POLL;
            line::reschedule(&state.pool, claimed, Some(job_id), 0, next_at).await
        }
        Ok(FillState::Done(Some(filled))) => {
            report.filled += usize::from(apply(state, claimed, &filled).await?);
            Ok(())
        }
        Ok(FillState::Done(None) | FillState::Failed) => {
            report.failed += usize::from(end(state, claimed, "failed").await?);
            Ok(())
        }
        Err(error) => put_off(state, claimed, error, report).await,
    }
}

/// Writes the answer into the fields that still want one. The card revision and the field
/// revisions stay: an edit the learner made before the answer arrived is not a conflict.
async fn apply(state: &AppState, claimed: &Claimed, filled: &Filled) -> Result<bool, StoreError> {
    let (user_id, card_id): (Uuid, Uuid) = (claimed.user_id, claimed.card_id);
    let now: OffsetDateTime = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some(found) = cards::lock(&mut tx, user_id, card_id).await? else {
        return Ok(false);
    };
    if !line::finish(&mut tx, claimed, "idle").await? {
        return Ok(false);
    }
    if found.deleted_at.is_none() && filled.known {
        let fields = cards::fields_of(&mut tx, user_id, card_id).await?;
        let mut content = found.content.clone();
        for field in wanted(&found, &fields) {
            let Some(value) = filled
                .fields
                .get(field.as_str())
                .and_then(|value| card::parse_value(field, value))
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            content.set(field, value);
            let revision = fields.get(&field).map_or(0, |row| row.revision);
            let row = FieldRow {
                source: Source::Ai,
                revision,
                previous: fields.get(&field).and_then(|row| row.previous.clone()),
            };
            cards::put_field(&mut tx, user_id, card_id, field, &row).await?;
        }
        if content != found.content {
            cards::save_content(&mut tx, user_id, card_id, &content, now).await?;
        }
    }
    tx.commit().await?;
    Ok(found.deleted_at.is_none())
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

    #[test]
    fn f07_r01_the_wait_doubles_up_to_an_hour() {
        assert_eq!(
            [1, 2, 3, 7, 8, 9].map(backoff_seconds),
            [30, 60, 120, 1920, 3600, 3600]
        );
    }
}
