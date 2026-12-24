//! What the progress screens are made of (F12). A step of its own reads the grading inbox and
//! asks `practice` for each graded attempt; it does not wait for the error log to succeed.
//! Only scores and counts are kept: no answer, key or text of the learner.

use std::collections::BTreeMap;

use sqlx::types::Json;

use crate::app::AppState;
use crate::apply::{BATCH, backoff_seconds};
use crate::practice::{AttemptDetail, DetailError};
use crate::store::attempt_progress::{self, Due, Row, TopicCount, TypeCount};

pub mod band;
pub mod view;

const MAX_SLUG_LENGTH: usize = 60;
const MAX_TOPIC_LENGTH: usize = 64;

/// What one sweep did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub filled: usize,
    pub skipped: usize,
    pub failed: usize,
}

enum Outcome {
    Filled,
    Skipped,
    Failed,
}

/// One sweep over the events whose attempt is not filled yet.
pub async fn run_once(state: &AppState) -> Report {
    let mut report = Report::default();
    let events = match read_due(state).await {
        Ok(events) => events,
        Err(error) => {
            tracing::warn!(error = %error, "cannot read the grading events");
            return report;
        }
    };
    for event in events {
        match fill(state, &event).await {
            Ok(Outcome::Filled) => report.filled += 1,
            Ok(Outcome::Skipped) => report.skipped += 1,
            Ok(Outcome::Failed) => report.failed += 1,
            Err(error) => {
                tracing::warn!(error = %error, "cannot keep a graded attempt");
                report.failed += 1;
                if let Err(error) = postpone(state, &event).await {
                    tracing::warn!(error = %error, "cannot postpone a grading event");
                }
            }
        }
    }
    report
}

async fn read_due(state: &AppState) -> Result<Vec<Due>, sqlx::Error> {
    let mut conn = state.pool.acquire().await?;
    attempt_progress::due(&mut conn, state.clock.now(), BATCH).await
}

async fn fill(state: &AppState, event: &Due) -> Result<Outcome, sqlx::Error> {
    let mut conn = state.pool.acquire().await?;
    let kept = attempt_progress::stored_version(&mut conn, event.user_id, event.attempt_id).await?;
    if kept.is_some_and(|version| version >= event.grade_version) {
        attempt_progress::mark_done(&mut conn, event.event_id, state.clock.now()).await?;
        return Ok(Outcome::Skipped);
    }
    drop(conn);
    let asked = state
        .practice
        .attempt_detail(event.user_id, event.attempt_id, Some(event.grade_version))
        .await;
    match asked {
        Ok(detail) if detail.attempt_id == event.attempt_id && detail.user_id == event.user_id => {
            let row = row_of(event, &detail);
            let mut tx = state.pool.begin().await?;
            attempt_progress::put(&mut tx, event.user_id, &row).await?;
            attempt_progress::mark_done(&mut tx, event.event_id, state.clock.now()).await?;
            tx.commit().await?;
            Ok(Outcome::Filled)
        }
        Ok(_) | Err(DetailError::NotFound) => {
            let mut conn = state.pool.acquire().await?;
            attempt_progress::mark_done(&mut conn, event.event_id, state.clock.now()).await?;
            Ok(Outcome::Skipped)
        }
        Err(DetailError::NotGraded | DetailError::Unavailable) => {
            postpone(state, event).await?;
            Ok(Outcome::Failed)
        }
    }
}

/// Reads the event again later, so that it does not hold back the newer ones.
async fn postpone(state: &AppState, event: &Due) -> Result<(), sqlx::Error> {
    let wait = time::Duration::seconds(backoff_seconds(event.progress_failures));
    let mut conn = state.pool.acquire().await?;
    attempt_progress::mark_failed(&mut conn, event.event_id, state.clock.now() + wait).await
}

fn row_of(event: &Due, detail: &AttemptDetail) -> Row {
    let max = detail
        .max
        .unwrap_or_else(|| i32::try_from(detail.questions.len()).unwrap_or(i32::MAX));
    Row {
        attempt_id: event.attempt_id,
        section_id: detail.section_id,
        skill: detail.skill.clone(),
        mode: detail.mode.clone(),
        submitted_at: detail.submitted_at.unwrap_or(detail.graded_at),
        grade_version: event.grade_version,
        raw: event.raw,
        max,
        band: detail.band,
        band_note: detail.band_note.clone(),
        band_table_version: detail.band_table_version,
        flags: detail.flags.clone(),
        source_kind: detail.source_kind.clone(),
        trust: detail.trust.clone(),
        by_type: Json(by_type(detail)),
        by_topic: Json(by_topic(detail)),
        local_day: None,
    }
}

/// `(answered, correct)` of the questions that share a key. A question left blank is answered
/// wrongly: it was part of the test.
fn tally<'a>(
    detail: &'a AttemptDetail,
    key: impl Fn(&'a crate::practice::DetailQuestion) -> Option<&'a str>,
) -> BTreeMap<&'a str, (i64, i64)> {
    let mut found: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for question in &detail.questions {
        if let Some(name) = key(question) {
            let counts = found.entry(name).or_default();
            counts.0 += 1;
            counts.1 += i64::from(question.correct);
        }
    }
    found
}

fn is_slug(text: &str) -> bool {
    text.len() <= MAX_SLUG_LENGTH
        && text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn by_type(detail: &AttemptDetail) -> Vec<TypeCount> {
    tally(detail, |question| {
        question.kind.as_deref().filter(|kind| is_slug(kind))
    })
    .into_iter()
    .map(|(kind, (answered, correct))| TypeCount {
        kind: kind.to_owned(),
        answered,
        correct,
    })
    .collect()
}

fn by_topic(detail: &AttemptDetail) -> Vec<TopicCount> {
    tally(detail, |question| {
        question
            .topic
            .as_deref()
            .filter(|topic| !topic.is_empty() && topic.len() <= MAX_TOPIC_LENGTH)
    })
    .into_iter()
    .map(|(topic, (answered, correct))| TopicCount {
        topic: topic.to_owned(),
        answered,
        correct,
    })
    .collect()
}
