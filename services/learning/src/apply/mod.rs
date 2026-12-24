//! Turns the grading events kept in `graded_events` into error rows (F09-R01, F09-R06, F09-R14).
//! One sweep reads the events that are due, asks `practice` for the graded questions of each,
//! and applies the plan of [`rules`] in one transaction per event under a lock on the attempt, so
//! two sweeps or two instances never apply the same event twice. A replay changes nothing.
//! Answers are copied into the tables and never logged or put in an event.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use common::events::NewEvent;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::app::AppState;
use crate::practice::{AttemptDetail, DetailError};
use crate::store::StoreError;
use crate::store::correct_answers::{self, NewRight};
use crate::store::error_instances::{self, NewRow};
use crate::store::graded_events::{self, GradedEvent};
use crate::store::patterns::{self, PatternKey};

pub mod rules;

pub const BATCH: i64 = 50;
pub const NEEDS_CHECK: &str = "NEEDS_CHECK";
const BACKOFF_BASE_SECONDS: i64 = 30;
const BACKOFF_MAX_SECONDS: i64 = 600;
pub const EVENT_NAME: &str = "learning.error.recorded.v1";

/// What one sweep did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub applied: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Debug, thiserror::Error)]
enum ApplyError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Event(#[from] common::events::EnqueueError),
}

enum Outcome {
    Applied,
    Skipped,
    /// Practice could not answer now: the event waits.
    Retry,
}

/// Seconds to wait after `failures` failed tries: 30, 60, 120 ... at most 10 minutes.
pub fn backoff_seconds(failures: i32) -> i64 {
    let shift = u32::try_from(failures.clamp(0, 10)).unwrap_or(10);
    (BACKOFF_BASE_SECONDS << shift).min(BACKOFF_MAX_SECONDS)
}

/// One sweep over the events that are due.
pub async fn run_once(state: &AppState) -> Report {
    let now = state.clock.now();
    let due = match state.pool.acquire().await {
        Ok(mut conn) => graded_events::due(&mut conn, now, BATCH).await,
        Err(error) => {
            tracing::warn!(error = %error, "cannot read the grading events");
            return Report::default();
        }
    };
    let events = match due {
        Ok(events) => events,
        Err(error) => {
            tracing::warn!(error = %error, "cannot read the grading events");
            return Report::default();
        }
    };
    let mut report = Report::default();
    for event in events {
        match apply_event(state, &event).await {
            Ok(Outcome::Applied) => report.applied += 1,
            Ok(Outcome::Skipped) => report.skipped += 1,
            Ok(Outcome::Retry) => report.failed += 1,
            Err(error) => {
                tracing::warn!(error = %error, "cannot apply a grading event");
                report.failed += 1;
            }
        }
    }
    report
}

/// Runs a sweep every `every` until the process stops.
pub fn spawn(state: Arc<AppState>, every: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let report = run_once(&state).await;
            if report.applied + report.skipped + report.failed > 0 {
                tracing::info!(
                    applied = report.applied,
                    skipped = report.skipped,
                    failed = report.failed,
                    "grading events swept"
                );
            }
            let progress = crate::progress::run_once(&state).await;
            if progress.filled + progress.skipped + progress.failed > 0 {
                tracing::info!(
                    filled = progress.filled,
                    skipped = progress.skipped,
                    failed = progress.failed,
                    "graded attempts kept for progress"
                );
            }
            tokio::time::sleep(every).await;
        }
    })
}

async fn finish_without_detail(
    state: &AppState,
    event: &GradedEvent,
    reason: &str,
) -> Result<Outcome, ApplyError> {
    let mut tx = state.pool.begin().await?;
    graded_events::lock_attempt(&mut tx, event.attempt_id).await?;
    graded_events::mark_applied(&mut tx, event.event_id, state.clock.now(), Some(reason)).await?;
    tx.commit().await?;
    Ok(Outcome::Skipped)
}

async fn apply_event(state: &AppState, event: &GradedEvent) -> Result<Outcome, ApplyError> {
    if event.skill != common::taxonomy::Skill::Listening {
        return finish_without_detail(state, event, "NOT_LISTENING").await;
    }
    {
        let mut conn = state.pool.acquire().await?;
        if graded_events::superseded(
            &mut conn,
            event.user_id,
            event.attempt_id,
            event.grade_version,
        )
        .await?
        {
            drop(conn);
            return finish_without_detail(state, event, "SUPERSEDED").await;
        }
    }
    let detail = state
        .practice
        .attempt_detail(event.user_id, event.attempt_id, Some(event.grade_version))
        .await;
    let detail = match detail {
        Ok(detail) if detail.attempt_id == event.attempt_id && detail.user_id == event.user_id => {
            detail
        }
        Ok(_) | Err(DetailError::NotFound) => {
            return finish_without_detail(state, event, "NOT_FOUND").await;
        }
        Err(DetailError::NotGraded | DetailError::Unavailable) => {
            let mut conn = state.pool.acquire().await?;
            let failures = graded_events::failures(&mut conn, event.event_id).await?;
            let retry_at = state.clock.now() + time::Duration::seconds(backoff_seconds(failures));
            graded_events::mark_failed(&mut conn, event.event_id, retry_at).await?;
            return Ok(Outcome::Retry);
        }
    };
    let mut tx = state.pool.begin().await?;
    graded_events::lock_attempt(&mut tx, event.attempt_id).await?;
    if !graded_events::lock_pending(&mut tx, event.event_id).await? {
        return Ok(Outcome::Skipped);
    }
    if graded_events::superseded(
        &mut tx,
        event.user_id,
        event.attempt_id,
        event.grade_version,
    )
    .await?
    {
        graded_events::mark_applied(
            &mut tx,
            event.event_id,
            state.clock.now(),
            Some("SUPERSEDED"),
        )
        .await?;
        tx.commit().await?;
        return Ok(Outcome::Skipped);
    }
    let touched = write_plan(state, &mut tx, event, &detail).await?;
    for (skill, code) in &touched {
        patterns::progress(&mut tx, event.user_id, skill, code, state.clock.now()).await?;
    }
    graded_events::mark_applied(&mut tx, event.event_id, state.clock.now(), None).await?;
    tx.commit().await?;
    tracing::debug!(codes = touched.len(), "grading event applied");
    Ok(Outcome::Applied)
}

/// The `(skill, code)` of every pattern the event touched.
type Touched = BTreeSet<(String, String)>;

async fn write_plan(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    event: &GradedEvent,
    detail: &AttemptDetail,
) -> Result<Touched, ApplyError> {
    let now = state.clock.now();
    let user = event.user_id;
    let skill = event.skill.as_str();
    let mode = event.mode.as_str();
    let existing: Vec<rules::Existing> = error_instances::of_attempt(tx, user, event.attempt_id)
        .await?
        .into_iter()
        .map(|row| rules::Existing {
            id: row.id,
            question_id: row.question_id,
            removed: row.removed,
            excluded_reason: row.excluded_reason,
        })
        .collect();
    let plan = rules::plan(event, detail, &existing);
    let mut touched = Touched::new();

    for new in &plan.new_errors {
        let id = state.ids.next_id();
        let row = NewRow {
            id,
            user_id: user,
            skill,
            mode,
            attempt_id: event.attempt_id,
            question_id: new.question_id,
            question_number: new.number,
            part: new.part,
            test_id: detail.test_id,
            section_id: detail.section_id,
            question_type: new.question_type.as_deref(),
            given: &new.given,
            correct: &new.correct,
            type_question_count: new.type_question_count,
            suggested_cause: new.suggested_cause.as_deref(),
            cause: new.cause.as_deref(),
            excluded_reason: new.excluded_reason,
            occurred_at: detail.graded_at,
            now,
        };
        if !error_instances::insert(tx, &row).await? || new.excluded_reason.is_some() {
            continue;
        }
        let cause = new.cause.as_deref().unwrap_or(NEEDS_CHECK);
        let pattern = join_pattern(state, tx, event, &new.code, cause, detail.graded_at).await?;
        error_instances::set_pattern(tx, user, id, pattern, now).await?;
        record(state, tx, event, id, pattern, &new.code, cause).await?;
        touched.insert((skill.to_owned(), new.code.clone()));
    }

    for rewrite in &plan.rewrites {
        error_instances::rewrite_answers(
            tx,
            user,
            rewrite.id,
            &rewrite.given,
            &rewrite.correct,
            now,
        )
        .await?;
    }
    for id in &plan.removals {
        error_instances::remove_regraded(tx, user, *id, now).await?;
    }
    for right in &plan.rights {
        correct_answers::insert(
            tx,
            &NewRight {
                attempt_id: event.attempt_id,
                question_id: right.question_id,
                user_id: user,
                skill,
                mode,
                code: &right.code,
                question_type: &right.question_type,
                occurred_at: detail.graded_at,
            },
        )
        .await?;
        touched.insert((skill.to_owned(), right.code.clone()));
    }
    for question_id in &plan.unrights {
        correct_answers::delete(tx, user, event.attempt_id, *question_id).await?;
    }
    for id in &plan.restores {
        error_instances::restore(tx, user, *id, now).await?;
        if let Some(code) = rejoin(state, tx, event, *id).await? {
            touched.insert((skill.to_owned(), code.code));
        }
    }
    for id in &plan.lifts {
        error_instances::lift_unreviewed(tx, user, *id, now).await?;
        if let Some(joined) = rejoin(state, tx, event, *id).await? {
            record(
                state,
                tx,
                event,
                *id,
                joined.pattern_id,
                &joined.code,
                &joined.cause,
            )
            .await?;
            touched.insert((skill.to_owned(), joined.code));
        }
    }
    Ok(touched)
}

struct Joined {
    pattern_id: Uuid,
    code: String,
    cause: String,
}

/// Puts a row that counts again (restored, or its unreviewed key was reviewed) in its pattern.
async fn rejoin(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    event: &GradedEvent,
    id: Uuid,
) -> Result<Option<Joined>, ApplyError> {
    let Some(facts) = error_instances::pattern_facts(tx, event.user_id, id).await? else {
        return Ok(None);
    };
    if facts.excluded_reason.is_some() {
        return Ok(None);
    }
    let code = facts
        .question_type
        .as_deref()
        .map_or_else(|| rules::OTHER_CODE.to_owned(), str::to_ascii_uppercase);
    let cause = facts.cause.unwrap_or_else(|| NEEDS_CHECK.to_owned());
    let pattern_id = join_pattern(state, tx, event, &code, &cause, facts.occurred_at).await?;
    error_instances::set_pattern(tx, event.user_id, id, pattern_id, state.clock.now()).await?;
    Ok(Some(Joined {
        pattern_id,
        code,
        cause,
    }))
}

async fn join_pattern(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    event: &GradedEvent,
    code: &str,
    cause: &str,
    occurred_at: OffsetDateTime,
) -> Result<Uuid, ApplyError> {
    let key = PatternKey {
        user_id: event.user_id,
        skill: event.skill.as_str(),
        code,
        cause,
    };
    Ok(patterns::attach_error(
        tx,
        &key,
        state.ids.next_id(),
        occurred_at,
        state.clock.now(),
    )
    .await?)
}

/// `learning.error.recorded.v1`: ids and codes only, never an answer, a key or a text.
async fn record(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    event: &GradedEvent,
    error_id: Uuid,
    pattern_id: Uuid,
    code: &str,
    cause: &str,
) -> Result<(), ApplyError> {
    state
        .outbox
        .enqueue(
            tx,
            NewEvent {
                name: EVENT_NAME.to_owned(),
                payload: json!({
                    "error_id": error_id,
                    "pattern_id": pattern_id,
                    "code": code,
                    "cause": cause,
                    "skill": event.skill.as_str(),
                    "mode": event.mode.as_str(),
                }),
                user_id: Some(event.user_id),
                trace_id: Uuid::now_v7().to_string(),
            },
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f09_r01_back_off_doubles_and_stops_at_ten_minutes() {
        let seconds: Vec<i64> = (0..7).map(backoff_seconds).collect();
        assert_eq!(seconds, [30, 60, 120, 240, 480, 600, 600]);
        assert_eq!(backoff_seconds(-3), 30);
        assert_eq!(backoff_seconds(i32::MAX), 600);
    }
}
