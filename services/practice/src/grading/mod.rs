//! Grading of a submitted attempt. `ensure_graded` is the one function the submit, the sweeper
//! and the result call use: it asks `content` for the keys with no transaction open, then writes
//! the grade, the state and the event in one. Called twice at once it still gives one grade.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::app::AppState;
use crate::domain::answers::VersionAnswers;
use crate::domain::band;
use crate::domain::clock::grade_backoff_ms;
use crate::domain::practice::{FLAG_GROUP_SELECTION, FLAG_RETAKE};
use crate::domain::state::{Event, State};
use crate::store::attempts::{self, AttemptRow, apply_event};
use crate::store::clock::{FLAG_INTERRUPTED, FLAG_LIMIT_EXCEEDED, FLAG_TIMED_OUT, plus_ms};
use crate::store::error::StoreError;
use crate::store::{band_tables, events, grades, save, snapshots};

pub mod compute;

pub const GRADE_VERSION: i32 = 1;
pub const FLAG_INCOMPLETE: &str = "INCOMPLETE_TEST";
/// A key that an AI proposed and nobody reviewed counted in this grade.
pub const FLAG_AI_ANSWER_KEY: &str = "AI_ANSWER_KEY";
/// The score is under the lowest row of the band table.
pub const NOTE_BELOW_4: &str = "BELOW_4";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The attempt is graded (now or before).
    Graded,
    /// Content could not answer; the sweeper tries again later.
    Waiting,
    /// Nothing to grade: the attempt is not closed, or it never started.
    NotApplicable,
}

fn waits_for_grade(row: &AttemptRow) -> bool {
    matches!(row.state(), State::Submitted | State::Expired) && row.started_at.is_some()
}

async fn record_failure(
    pool: &PgPool,
    state: &AppState,
    row: &AttemptRow,
) -> Result<(), sqlx::Error> {
    let now = state.clock.now();
    let failed = row.grade_attempts.saturating_add(1);
    sqlx::query(
        "UPDATE attempts SET grade_attempts = $2, grade_retry_at = $3 \
         WHERE id = $1 AND state IN ('submitted', 'expired')",
    )
    .bind(row.id)
    .bind(failed)
    .bind(plus_ms(now, grade_backoff_ms(failed)))
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn answers_of(state: &AppState, row: &AttemptRow) -> Option<VersionAnswers> {
    match state.content.answers(row.user_id, row.version_id).await {
        Ok(value) => {
            let read = VersionAnswers::from_value(value);
            if read.is_none() {
                tracing::error!("content sent answers of the wrong shape");
            }
            read.filter(|read| read.version_id == row.version_id)
        }
        Err(error) => {
            tracing::warn!(error = %error, "content cannot give the answers to grade");
            None
        }
    }
}

fn flags_of(row: &AttemptRow, incomplete: bool, ai_key: bool) -> Vec<String> {
    let mut flags: Vec<String> = [
        FLAG_INTERRUPTED,
        FLAG_LIMIT_EXCEEDED,
        FLAG_TIMED_OUT,
        FLAG_RETAKE,
        FLAG_GROUP_SELECTION,
    ]
    .into_iter()
    .filter(|flag| row.flags.iter().any(|found| found == flag))
    .map(str::to_owned)
    .collect();
    if incomplete {
        flags.push(FLAG_INCOMPLETE.to_owned());
    }
    if ai_key {
        flags.push(FLAG_AI_ANSWER_KEY.to_owned());
    }
    flags
}

/// Grades the attempt if it is closed and not graded yet.
pub async fn ensure_graded(state: &AppState, attempt_id: Uuid) -> Result<Outcome, StoreError> {
    let (row, snapshot) = {
        let mut conn = state.pool.acquire().await?;
        let Some(row) = attempts::get_by_id(&mut conn, attempt_id).await? else {
            return Ok(Outcome::NotApplicable);
        };
        if row.state() == State::Graded {
            return Ok(Outcome::Graded);
        }
        if !waits_for_grade(&row) {
            return Ok(Outcome::NotApplicable);
        }
        let snapshot = snapshots::get(&mut conn, attempt_id).await?;
        (row, snapshot)
    };
    let (Some(snapshot), Some(answers)) = (snapshot, answers_of(state, &row).await) else {
        record_failure(&state.pool, state, &row).await?;
        return Ok(Outcome::Waiting);
    };
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some(row) = attempts::lock_by_id(&mut tx, attempt_id).await? else {
        return Ok(Outcome::NotApplicable);
    };
    if row.state() == State::Graded {
        return Ok(Outcome::Graded);
    }
    if !waits_for_grade(&row) {
        return Ok(Outcome::NotApplicable);
    }
    let responses: BTreeMap<Uuid, Value> = save::all_current(&mut tx, attempt_id)
        .await?
        .into_iter()
        .map(|found| (found.question_id, found.value))
        .collect();
    let computed = compute::compute(&snapshot, &answers, &responses);
    let flags = flags_of(&row, computed.incomplete, computed.ai_key);
    let mut band_value = None;
    let mut band_version = None;
    let mut band_note = None;
    if !computed.incomplete
        && computed.max == band::EXAM_QUESTIONS
        && row.skill == "listening"
        && row.selection.is_none()
        && let Some(table) = band_tables::active(&mut tx, &row.skill).await?
    {
        if band::lowest_raw(&table.rows).is_some_and(|lowest| computed.raw < lowest) {
            band_note = Some(NOTE_BELOW_4);
        } else if let Some(found) = band::lookup(&table.rows, computed.raw) {
            band_value = Some(f64::from(found));
            band_version = Some(table.version);
        }
    }
    let event_id = events::graded(
        &mut tx,
        &state.outbox,
        &events::Graded {
            row: &row,
            grade_version: GRADE_VERSION,
            raw: computed.raw,
            band: band_value,
            flags: &flags,
            wrong_question_ids: &computed.wrong_question_ids,
        },
    )
    .await?;
    let written = grades::insert(
        &mut tx,
        &grades::NewGrade {
            id: state.ids.next_id(),
            attempt_id,
            grade_version: GRADE_VERSION,
            raw: computed.raw,
            max: computed.max,
            band: band_value,
            band_table_version: band_version,
            band_note,
            flags: &flags,
            items: &computed.items,
            event_id,
            now,
        },
    )
    .await?;
    if !written {
        return Ok(Outcome::Graded);
    }
    apply_event(&mut tx, attempt_id, Event::Grade, now).await?;
    sqlx::query("UPDATE attempts SET grade_retry_at = NULL WHERE id = $1")
        .bind(attempt_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Outcome::Graded)
}
