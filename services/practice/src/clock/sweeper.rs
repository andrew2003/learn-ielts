//! The sweeper. One tick looks at the attempts that need the clock and handles each in its own
//! short transaction through the functions the requests use, so a tick and a request never do
//! the work twice. A failing attempt never stops the tick. Logs carry counts only.

use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::app::AppState;
use crate::domain::clock::{CLOSE_GRACE_MS, SIGNAL_LOST_MS, STALE_SOUND_CHECK_MS};
use crate::domain::rules::INTERRUPT_TOTAL_MS;
use crate::grading::{self, Outcome};
use crate::store::attempts;
use crate::store::clock::{FLAG_LIMIT_EXCEEDED, plus_ms, settle};
use crate::store::error::StoreError;

/// Attempts looked at, and attempts graded, in one tick.
const CLOCK_BATCH: i64 = 50;
const GRADE_BATCH: i64 = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub settled: usize,
    pub closed: usize,
    pub graded: usize,
    pub waiting: usize,
    pub failed: usize,
}

/// The attempts the clock may owe something to.
async fn clock_candidates(state: &AppState) -> Result<Vec<Uuid>, sqlx::Error> {
    let now = state.clock.now();
    let lost_before = plus_ms(now, -SIGNAL_LOST_MS);
    let close_before = plus_ms(now, -CLOSE_GRACE_MS);
    let stale_before = plus_ms(now, -STALE_SOUND_CHECK_MS);
    sqlx::query_scalar(
        "SELECT id FROM attempts WHERE \
           (state IN ('listening', 'review_2min') AND left_at IS NULL \
              AND lease_last_seen_at < $1 AND NOT ($5 = ANY(flags))) \
        OR (state IN ('listening', 'review_2min') AND deadline_at <= $2) \
        OR (state = 'interrupted' AND interrupted_at + make_interval(secs => \
              GREATEST($6::float8 - interrupted_total_ms, 0) / 1000.0) < $4) \
        OR (state = 'sound_check' AND lease_last_seen_at < $3) \
         ORDER BY lease_last_seen_at LIMIT $7",
    )
    .bind(lost_before)
    .bind(close_before)
    .bind(stale_before)
    .bind(now)
    .bind(FLAG_LIMIT_EXCEEDED)
    .bind(f64::from(INTERRUPT_TOTAL_MS))
    .bind(CLOCK_BATCH)
    .fetch_all(&state.pool)
    .await
}

async fn grade_candidates(state: &AppState) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM attempts WHERE state IN ('submitted', 'expired') AND started_at IS NOT NULL \
         AND (grade_retry_at IS NULL OR grade_retry_at <= $1) \
         ORDER BY grade_retry_at NULLS FIRST, submitted_at LIMIT $2",
    )
    .bind(state.clock.now())
    .bind(GRADE_BATCH)
    .fetch_all(&state.pool)
    .await
}

/// Settles one attempt under its row lock. `true` when it was closed by time.
async fn settle_one(state: &AppState, id: Uuid) -> Result<Option<bool>, StoreError> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some(row) = attempts::try_lock_by_id(&mut tx, id).await? else {
        return Ok(None);
    };
    let before = row.state();
    let after = settle(&mut tx, &state.outbox, row, now).await?;
    tx.commit().await?;
    Ok(Some(!before.is_submitted() && after.state().is_submitted()))
}

/// One tick.
pub async fn run_once(state: &AppState) -> SweepReport {
    let mut report = SweepReport::default();
    let mut to_grade: Vec<Uuid> = Vec::new();
    match clock_candidates(state).await {
        Ok(ids) => {
            for id in ids {
                match settle_one(state, id).await {
                    Ok(Some(closed)) => {
                        report.settled += 1;
                        if closed {
                            report.closed += 1;
                            to_grade.push(id);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        report.failed += 1;
                        tracing::error!(error = ?error, "the clock could not settle an attempt");
                    }
                }
            }
        }
        Err(error) => {
            report.failed += 1;
            tracing::error!(error = %error, "the sweeper cannot list attempts");
        }
    }
    match grade_candidates(state).await {
        Ok(ids) => {
            for id in ids {
                if !to_grade.contains(&id) {
                    to_grade.push(id);
                }
            }
        }
        Err(error) => {
            report.failed += 1;
            tracing::error!(error = %error, "the sweeper cannot list attempts to grade");
        }
    }
    for id in to_grade {
        match grading::ensure_graded(state, id).await {
            Ok(Outcome::Graded) => report.graded += 1,
            Ok(Outcome::Waiting) => report.waiting += 1,
            Ok(Outcome::NotApplicable) => {}
            Err(error) => {
                report.failed += 1;
                tracing::error!(error = ?error, "grading failed");
            }
        }
    }
    report
}

/// Runs a tick every `every`, for as long as the service lives.
pub fn spawn(state: Arc<AppState>, every: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            let report = run_once(&state).await;
            if report != SweepReport::default() {
                tracing::info!(
                    settled = report.settled,
                    closed = report.closed,
                    graded = report.graded,
                    waiting = report.waiting,
                    failed = report.failed,
                    "sweeper tick"
                );
            }
        }
    })
}
