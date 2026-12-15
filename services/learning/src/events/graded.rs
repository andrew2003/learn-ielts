//! `practice.attempt.graded.v1` and `practice.attempt.regraded.v1`: kept once in the inbox
//! `graded_events`. Making error rows from them is a later step that reads the inbox.

use std::sync::Arc;

use async_nats::jetstream::Context;
use common::events::{
    Clock, ConsumerError, ConsumerSpec, EventContext, EventHandler, HandlerError, ReceivedEvent,
    ensure_consumer, run_consumer,
};
use common::taxonomy::Skill;
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::watch;
use uuid::Uuid;

use crate::lock::ExamLock;
use crate::store::graded_events::{self, GradedEvent, Kind, Mode};

/// First token of the subjects of `practice`.
pub const PRACTICE_SUBJECT_ROOT: &str = "practice";
pub const PRACTICE_STREAM: &str = "PRACTICE";
pub const GRADED_CONSUMER: &str = "learning-graded";
pub const REGRADED_CONSUMER: &str = "learning-regraded";

const MAX_SECTIONS: usize = 64;
const MAX_QUESTIONS: usize = 1_000;
const MAX_FLAGS: usize = 32;
const MAX_FLAG_CHARS: usize = 64;
const MAX_BAND: f64 = 9.0;

/// What is read from the payload. Closed: a field that is not named here, at any depth, is
/// dropped and never stored. No `flatten`, no catch-all value.
#[derive(Debug, Deserialize)]
struct Payload {
    attempt_id: Uuid,
    user_id: Uuid,
    section_ids: Vec<Uuid>,
    grade_version: i32,
    #[serde(default)]
    correction_id: Option<Uuid>,
    skill: Skill,
    mode: Mode,
    raw: i32,
    #[serde(default)]
    band: Option<f64>,
    #[serde(default)]
    flags: Vec<String>,
    #[serde(default)]
    wrong_question_ids: Vec<Uuid>,
}

fn flag_is_valid(flag: &str) -> bool {
    !flag.is_empty()
        && flag.len() <= MAX_FLAG_CHARS
        && flag.starts_with(|c: char| c.is_ascii_uppercase())
        && flag
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

impl Payload {
    fn is_in_range(&self) -> bool {
        self.grade_version >= 1
            && self.raw >= 0
            && self.section_ids.len() <= MAX_SECTIONS
            && self.wrong_question_ids.len() <= MAX_QUESTIONS
            && self.flags.len() <= MAX_FLAGS
            && self.flags.iter().all(|flag| flag_is_valid(flag))
            && self
                .band
                .is_none_or(|band| (0.0..=MAX_BAND).contains(&band))
    }
}

/// Writes one inbox row for each grading event. Texts of errors never carry the payload.
pub struct GradedHandler {
    subject_root: String,
    clock: Arc<dyn Clock>,
    lock: Option<Arc<ExamLock>>,
}

impl GradedHandler {
    pub fn new(subject_root: &str, clock: Arc<dyn Clock>) -> Self {
        Self {
            subject_root: subject_root.to_owned(),
            clock,
            lock: None,
        }
    }

    /// Every event of a user makes the exam lock ask `practice` again for that user: an
    /// attempt that was just graded no longer holds the transcript closed.
    #[must_use]
    pub fn with_lock(mut self, lock: Arc<ExamLock>) -> Self {
        self.lock = Some(lock);
        self
    }

    /// `<root>.attempt.graded.v1` is `graded`, `<root>.attempt.regraded.v1` is `regraded`.
    fn kind_of(&self, subject: &str) -> Option<Kind> {
        let rest = subject
            .strip_prefix(self.subject_root.as_str())?
            .strip_prefix(".attempt.")?;
        match rest {
            "graded.v1" => Some(Kind::Graded),
            "regraded.v1" => Some(Kind::Regraded),
            _ => None,
        }
    }
}

impl EventHandler for GradedHandler {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        let kind = self
            .kind_of(&event.subject)
            .ok_or_else(|| HandlerError::new("not a grading event"))?;
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("grading event has the wrong shape"))?;
        if !payload.is_in_range() {
            return Err(HandlerError::new("grading event has a value out of range"));
        }
        if event.user_id != Some(payload.user_id) {
            return Err(HandlerError::new("grading event is for another user"));
        }
        if let Some(lock) = &self.lock {
            lock.forget(payload.user_id);
        }
        let row = GradedEvent {
            event_id: event.event_id,
            kind,
            attempt_id: payload.attempt_id,
            user_id: payload.user_id,
            grade_version: payload.grade_version,
            correction_id: payload.correction_id,
            skill: payload.skill,
            mode: payload.mode,
            section_ids: payload.section_ids,
            raw: payload.raw,
            band: payload.band,
            flags: payload.flags,
            wrong_question_ids: payload.wrong_question_ids,
            occurred_at: event.occurred_at,
            received_at: self.clock.now(),
        };
        graded_events::insert(transaction, &row).await?;
        Ok(())
    }
}

/// Where the grading events come from.
#[derive(Debug, Clone)]
pub struct Source {
    pub stream: String,
    pub subject_root: String,
}

impl Source {
    pub fn practice() -> Self {
        Self {
            stream: PRACTICE_STREAM.to_owned(),
            subject_root: PRACTICE_SUBJECT_ROOT.to_owned(),
        }
    }

    pub fn graded_spec(&self) -> ConsumerSpec {
        self.spec(GRADED_CONSUMER, "graded")
    }

    pub fn regraded_spec(&self) -> ConsumerSpec {
        self.spec(REGRADED_CONSUMER, "regraded")
    }

    fn spec(&self, durable: &str, verb: &str) -> ConsumerSpec {
        ConsumerSpec {
            stream: self.stream.clone(),
            durable_name: durable.to_owned(),
            filter_subject: format!("{}.attempt.{verb}.v1", self.subject_root),
        }
    }
}

async fn stopped(mut signal: watch::Receiver<bool>) {
    while !*signal.borrow() {
        if signal.changed().await.is_err() {
            return;
        }
    }
}

/// Listens on both subjects until `shutdown` turns true (or its sender is dropped). The two
/// durable consumers share one handler and one inbox.
pub async fn run_graded_consumers(
    jetstream: &Context,
    source: &Source,
    pool: &PgPool,
    handler: &GradedHandler,
    context: &EventContext,
    shutdown: watch::Receiver<bool>,
) -> Result<(), ConsumerError> {
    let graded = ensure_consumer(jetstream, &source.graded_spec()).await?;
    let regraded = ensure_consumer(jetstream, &source.regraded_spec()).await?;
    let first = run_consumer(
        &graded,
        pool,
        GRADED_CONSUMER,
        handler,
        context,
        stopped(shutdown.clone()),
    );
    let second = run_consumer(
        &regraded,
        pool,
        REGRADED_CONSUMER,
        handler,
        context,
        stopped(shutdown),
    );
    futures_util::future::join(first, second).await;
    Ok(())
}
