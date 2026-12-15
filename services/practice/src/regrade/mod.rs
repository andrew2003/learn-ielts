//! Grading again after the learner corrected an answer key. The consumer of the correction event
//! only writes a row of `regrade_requests`; this worker does the rest, with no transaction open
//! while `content` is asked. For each graded attempt of that learner that holds the question, the
//! attempt is graded again with the keys `content` gives now. Only when a right/wrong mark (or
//! the number of scored questions) changed, a new grade is added and `regraded` is sent; the old
//! grade is never touched. Logs carry counts and ids only.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;

use crate::app::AppState;
use crate::domain::answers::VersionAnswers;
use crate::domain::clock::grade_backoff_ms;
use crate::domain::state::State;
use crate::grading::compute::{self, Computed};
use crate::grading::{self, FLAG_AI_ANSWER_KEY};
use crate::store::clock::plus_ms;
use crate::store::error::StoreError;
use crate::store::regrades::{
    self, OUTCOME_REGRADED, OUTCOME_UNCHANGED, Request, STATE_DONE, STATE_FAILED,
};
use crate::store::{attempts, events, grades, save, snapshots};

pub const CODE_CONTENT_UNAVAILABLE: &str = "CONTENT_UNAVAILABLE";
pub const CODE_ATTEMPT_FAILED: &str = "REGRADE_FAILED";

/// Failed tries after which a request is given up.
pub const MAX_TRIES: i32 = 20;
/// Attempts handled for one request in one run.
pub const BATCH: i64 = 200;
/// Requests looked at in one run.
const REQUESTS_PER_RUN: i64 = 20;
/// The wait while an attempt of the learner is still waiting for its first grade.
pub const WAIT_MS: i64 = 30_000;
pub const INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RegradeReport {
    pub requests: usize,
    pub regraded: usize,
    pub unchanged: usize,
    pub waiting: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handled {
    Regraded,
    Unchanged,
    /// Nothing to do for this attempt (it changed under the worker, or it does not hold the question).
    Skipped,
}

/// The right/wrong mark of every question of a stored grade.
fn marks(items: &Value) -> BTreeMap<String, bool> {
    items
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("question_id")?.as_str()?.to_owned();
                    Some((id, item.get("correct")?.as_bool()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether grading again gives another result than the stored grade: a mark moved, the number of
/// scored questions moved, or the grade stopped (or started) counting a key nobody reviewed.
pub(crate) fn differs(previous: &grades::GradeRow, computed: &Computed) -> bool {
    let before = marks(&previous.items.0);
    let after = marks(&computed.items);
    let had_ai_key = previous.flags.iter().any(|flag| flag == FLAG_AI_ANSWER_KEY);
    before != after || previous.max != computed.max || had_ai_key != computed.ai_key
}

async fn regrade_attempt(
    state: &AppState,
    request: &Request,
    attempt_id: Uuid,
    answers: &VersionAnswers,
) -> Result<Handled, StoreError> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some(row) = attempts::lock_by_id(&mut tx, attempt_id).await? else {
        return Ok(Handled::Skipped);
    };
    if row.user_id != request.user_id
        || row.version_id != request.version_id
        || row.state() != State::Graded
    {
        return Ok(Handled::Skipped);
    }
    if regrades::attempt_seen(&mut tx, attempt_id, request.correction_id).await? {
        return Ok(Handled::Skipped);
    }
    let Some(snapshot) = snapshots::get(&mut tx, attempt_id).await? else {
        return Ok(Handled::Skipped);
    };
    if !snapshot
        .questions
        .iter()
        .any(|question| question.id == request.question_id)
    {
        return Ok(Handled::Skipped);
    }
    let Some(previous) = grades::latest(&mut tx, attempt_id).await? else {
        return Ok(Handled::Skipped);
    };
    let responses: BTreeMap<Uuid, Value> = save::all_current(&mut tx, attempt_id)
        .await?
        .into_iter()
        .map(|found| (found.question_id, found.value))
        .collect();
    let computed = compute::compute(&snapshot, answers, &responses);
    if !differs(&previous, &computed) {
        let written = regrades::record_attempt(
            &mut tx,
            attempt_id,
            request.correction_id,
            OUTCOME_UNCHANGED,
            None,
            now,
        )
        .await?;
        tx.commit().await?;
        return Ok(if written {
            Handled::Unchanged
        } else {
            Handled::Skipped
        });
    }
    let band = grading::band_of(&mut tx, &row, &computed, previous.band_table_version).await?;
    let flags = grading::flags_of(&row, computed.incomplete, computed.ai_key);
    let grade_version = previous.grade_version.saturating_add(1);
    let event_id = events::regraded(
        &mut tx,
        &state.outbox,
        &events::Graded {
            row: &row,
            grade_version,
            raw: computed.raw,
            band: band.value,
            flags: &flags,
            wrong_question_ids: &computed.wrong_question_ids,
        },
        request.correction_id,
    )
    .await?;
    let written = grades::insert(
        &mut tx,
        &grades::NewGrade {
            id: state.ids.next_id(),
            attempt_id,
            grade_version,
            raw: computed.raw,
            max: computed.max,
            band: band.value,
            band_table_version: band.version,
            band_note: band.note,
            flags: &flags,
            items: &computed.items,
            event_id,
            correction_id: Some(request.correction_id),
            now,
        },
    )
    .await?;
    if !written {
        return Ok(Handled::Unchanged);
    }
    let recorded = regrades::record_attempt(
        &mut tx,
        attempt_id,
        request.correction_id,
        OUTCOME_REGRADED,
        Some(grade_version),
        now,
    )
    .await?;
    if !recorded {
        return Ok(Handled::Unchanged);
    }
    tx.commit().await?;
    Ok(Handled::Regraded)
}

/// A failure of the request itself: another try later, or given up after [`MAX_TRIES`].
async fn fail_try(
    state: &AppState,
    request: &Request,
    code: &str,
    after_attempt: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let now = state.clock.now();
    let tries = request.attempts.saturating_add(1);
    if tries >= MAX_TRIES {
        regrades::finish(
            &state.pool,
            request.correction_id,
            STATE_FAILED,
            Some(code),
            tries,
            now,
        )
        .await?;
        tracing::error!(tries, code, "a regrade request was given up");
    } else {
        regrades::postpone(
            &state.pool,
            request.correction_id,
            tries,
            plus_ms(now, grade_backoff_ms(tries)),
            after_attempt,
        )
        .await?;
    }
    Ok(tries >= MAX_TRIES)
}

async fn handle_request(
    state: &AppState,
    request: &Request,
    report: &mut RegradeReport,
) -> Result<(), sqlx::Error> {
    if regrades::grading_pending(&state.pool, request).await? {
        regrades::postpone(
            &state.pool,
            request.correction_id,
            request.attempts,
            plus_ms(state.clock.now(), WAIT_MS),
            request.after_attempt,
        )
        .await?;
        report.waiting += 1;
        return Ok(());
    }
    let candidates = regrades::candidates(&state.pool, request, BATCH).await?;
    if candidates.is_empty() {
        regrades::finish(
            &state.pool,
            request.correction_id,
            STATE_DONE,
            None,
            request.attempts,
            state.clock.now(),
        )
        .await?;
        return Ok(());
    }
    let Some(answers) = grading::fetch_answers(state, request.user_id, request.version_id).await
    else {
        report.failed += 1;
        fail_try(
            state,
            request,
            CODE_CONTENT_UNAVAILABLE,
            request.after_attempt,
        )
        .await?;
        return Ok(());
    };
    let mut failed_here = 0;
    for attempt_id in &candidates {
        match regrade_attempt(state, request, *attempt_id, &answers).await {
            Ok(Handled::Regraded) => report.regraded += 1,
            Ok(Handled::Unchanged) => report.unchanged += 1,
            Ok(Handled::Skipped) => {}
            Err(error) => {
                failed_here += 1;
                report.failed += 1;
                tracing::error!(attempt_id = %attempt_id, error = ?error, "an attempt could not be regraded");
            }
        }
    }
    if failed_here > 0 {
        fail_try(state, request, CODE_ATTEMPT_FAILED, request.after_attempt).await?;
    } else if i64::try_from(candidates.len()).is_ok_and(|found| found >= BATCH) {
        regrades::postpone(
            &state.pool,
            request.correction_id,
            request.attempts,
            state.clock.now(),
            candidates.last().copied(),
        )
        .await?;
    } else {
        regrades::finish(
            &state.pool,
            request.correction_id,
            STATE_DONE,
            None,
            request.attempts,
            state.clock.now(),
        )
        .await?;
    }
    Ok(())
}

/// One run: every pending request whose time has come.
pub async fn run_once(state: &AppState) -> RegradeReport {
    let mut report = RegradeReport::default();
    let due = match regrades::due(&state.pool, state.clock.now(), REQUESTS_PER_RUN).await {
        Ok(due) => due,
        Err(error) => {
            report.failed += 1;
            tracing::error!(error = %error, "cannot list the regrade requests");
            return report;
        }
    };
    for request in &due {
        report.requests += 1;
        if let Err(error) = handle_request(state, request, &mut report).await {
            report.failed += 1;
            tracing::error!(error = %error, "a regrade request could not be handled");
        }
    }
    report
}

/// Runs every `every`, for as long as the service lives.
pub fn spawn(state: Arc<AppState>, every: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            let report = run_once(&state).await;
            if report != RegradeReport::default() {
                tracing::info!(
                    requests = report.requests,
                    regraded = report.regraded,
                    unchanged = report.unchanged,
                    waiting = report.waiting,
                    failed = report.failed,
                    "regrade run"
                );
            }
        }
    })
}
