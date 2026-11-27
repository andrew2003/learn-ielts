//! The server clock applied to the attempt row. `settle` is the only place that applies a due
//! pause, a forced end of a pause or a close by time; every call that reads or changes an
//! attempt settles it first, under the row lock, so what it shows is true.

use common::events::Outbox;
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::attempts::{self, AttemptRow, apply_event};
use super::error::StoreError;
use super::events;
use crate::domain::clock::{self, millis_between};
use crate::domain::state::{Event, State};

pub const FLAG_INTERRUPTED: &str = "INTERRUPTED";
pub const FLAG_LIMIT_EXCEEDED: &str = "INTERRUPT_LIMIT_EXCEEDED";
pub const FLAG_TIMED_OUT: &str = "TIMED_OUT";

type Tx<'a> = Transaction<'a, Postgres>;

/// The attempt is running: the clock counts down and the learner is expected to be there.
pub fn is_running(state: State) -> bool {
    matches!(state, State::Listening | State::Review2Min)
}

fn has_flag(row: &AttemptRow, flag: &str) -> bool {
    row.flags.iter().any(|found| found == flag)
}

pub async fn add_flags(
    tx: &mut Tx<'_>,
    attempt_id: Uuid,
    flags: &[&str],
) -> Result<(), sqlx::Error> {
    for flag in flags {
        sqlx::query(
            "UPDATE attempts SET flags = array_append(flags, $2) \
             WHERE id = $1 AND NOT ($2 = ANY(flags))",
        )
        .bind(attempt_id)
        .bind(*flag)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn reload(tx: &mut Tx<'_>, id: Uuid) -> Result<AttemptRow, StoreError> {
    attempts::get_by_id(tx, id)
        .await?
        .ok_or(StoreError::Missing)
}

/// The pause starts when the learner was last heard from, not when the silence is noticed.
async fn start_pause(tx: &mut Tx<'_>, row: &AttemptRow) -> Result<(), StoreError> {
    apply_event(tx, row.id, Event::Interrupt, row.lease_last_seen_at).await?;
    sqlx::query(
        "UPDATE attempts SET interrupted_at = $2, interruption_count = interruption_count + 1 \
         WHERE id = $1",
    )
    .bind(row.id)
    .bind(row.lease_last_seen_at)
    .execute(&mut **tx)
    .await?;
    add_flags(tx, row.id, &[FLAG_INTERRUPTED]).await?;
    Ok(())
}

/// Ends the pause at `at`: the clock stops for the part of the gap the budget covers; the rest
/// of it ran.
async fn end_pause(
    tx: &mut Tx<'_>,
    row: &AttemptRow,
    at: OffsetDateTime,
) -> Result<(), StoreError> {
    let Some(started) = row.interrupted_at else {
        return Ok(());
    };
    let credit = clock::plan_interruption(
        row.interruption_count.saturating_sub(1),
        row.interrupted_total_ms,
        millis_between(started, at),
    );
    apply_event(tx, row.id, Event::Resume, at).await?;
    sqlx::query(
        "UPDATE attempts SET interrupted_at = NULL, \
         interrupted_total_ms = interrupted_total_ms + $2, \
         deadline_at = deadline_at + make_interval(secs => $2::float8 / 1000.0) \
         WHERE id = $1",
    )
    .bind(row.id)
    .bind(credit.credited_ms)
    .execute(&mut **tx)
    .await?;
    if credit.limit_hit {
        add_flags(tx, row.id, &[FLAG_LIMIT_EXCEEDED]).await?;
    }
    Ok(())
}

/// Time is up: the attempt is closed at its deadline, as if the learner had submitted then.
async fn close_by_time(
    tx: &mut Tx<'_>,
    outbox: &Outbox,
    row: &AttemptRow,
    deadline: OffsetDateTime,
) -> Result<(), StoreError> {
    apply_event(tx, row.id, Event::Expire, deadline).await?;
    add_flags(tx, row.id, &[FLAG_TIMED_OUT]).await?;
    sqlx::query("UPDATE attempts SET left_at = NULL, grade_retry_at = NULL WHERE id = $1")
        .bind(row.id)
        .execute(&mut **tx)
        .await?;
    let closed = reload(tx, row.id).await?;
    events::submitted(tx, outbox, &closed).await
}

/// Applies whatever the clock owes the attempt at `now`. The caller holds the row lock. Returns
/// the row as it is afterwards.
pub async fn settle(
    tx: &mut Tx<'_>,
    outbox: &Outbox,
    row: AttemptRow,
    now: OffsetDateTime,
) -> Result<AttemptRow, StoreError> {
    let mut row = row;
    let mut changed = false;
    if row.state() == State::SoundCheck && clock::sound_check_is_stale(row.lease_last_seen_at, now)
    {
        apply_event(tx, row.id, Event::Expire, now).await?;
        return reload(tx, row.id).await;
    }
    if let (true, Some(deadline)) = (is_running(row.state()), row.deadline_at) {
        let lost = clock::signal_lost(
            row.lease_last_seen_at,
            row.tab_hidden_since.is_some(),
            row.left_at.is_some(),
            now,
        );
        if lost && !clock::close_due(deadline, row.lease_last_seen_at) {
            if clock::may_pause(row.interruption_count, row.interrupted_total_ms) {
                start_pause(tx, &row).await?;
            } else if !has_flag(&row, FLAG_LIMIT_EXCEEDED) {
                add_flags(tx, row.id, &[FLAG_INTERRUPTED, FLAG_LIMIT_EXCEEDED]).await?;
            }
            changed = true;
        }
    }
    if changed {
        row = reload(tx, row.id).await?;
    }
    if let (State::Interrupted, Some(started)) = (row.state(), row.interrupted_at) {
        let due = clock::forced_resume_at(started, row.interrupted_total_ms);
        if now > due {
            end_pause(tx, &row, due).await?;
            // The silence outlasted the budget, so part of it ran.
            add_flags(tx, row.id, &[FLAG_LIMIT_EXCEEDED]).await?;
            row = reload(tx, row.id).await?;
        }
    }
    if let (true, Some(deadline)) = (is_running(row.state()), row.deadline_at)
        && clock::close_due(deadline, now)
    {
        close_by_time(tx, outbox, &row, deadline).await?;
        row = reload(tx, row.id).await?;
    }
    Ok(row)
}

/// The holder of the lease was heard from: note it, clear a leave and end a pause. Call it only
/// after the lease was checked.
pub async fn alive(
    tx: &mut Tx<'_>,
    row: AttemptRow,
    now: OffsetDateTime,
) -> Result<AttemptRow, StoreError> {
    sqlx::query("UPDATE attempts SET lease_last_seen_at = $2, left_at = NULL WHERE id = $1")
        .bind(row.id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    let row = reload(tx, row.id).await?;
    if row.state() == State::Interrupted {
        end_pause(tx, &row, now).await?;
        return reload(tx, row.id).await;
    }
    Ok(row)
}

/// The learner pressed Leave: the clock keeps running and nothing is credited.
pub async fn leave(tx: &mut Tx<'_>, id: Uuid, now: OffsetDateTime) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE attempts SET left_at = $2, lease_last_seen_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The exam starts: the deadline is the audio, the start grace and the review time from now.
pub async fn set_initial_deadline(
    tx: &mut Tx<'_>,
    id: Uuid,
    started: OffsetDateTime,
    audio_total_ms: i64,
    review_ms: i64,
) -> Result<(), sqlx::Error> {
    let deadline = clock::initial_deadline(started, audio_total_ms, review_ms);
    sqlx::query("UPDATE attempts SET deadline_at = $2 WHERE id = $1")
        .bind(id)
        .bind(deadline)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The audio ended: the review time starts now.
pub async fn shorten_to_review(
    tx: &mut Tx<'_>,
    row: &AttemptRow,
    now: OffsetDateTime,
    review_ms: i64,
) -> Result<(), sqlx::Error> {
    let Some(deadline) = row.deadline_at else {
        return Ok(());
    };
    sqlx::query("UPDATE attempts SET deadline_at = $2 WHERE id = $1")
        .bind(row.id)
        .bind(clock::deadline_after_audio(deadline, now, review_ms))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The tab was hidden (`Some(now)`) or is visible again (`None`).
pub async fn set_tab_hidden(
    tx: &mut Tx<'_>,
    id: Uuid,
    since: Option<OffsetDateTime>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE attempts SET tab_hidden_since = $2 WHERE id = $1")
        .bind(id)
        .bind(since)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn set_audio_pos(tx: &mut Tx<'_>, id: Uuid, position_ms: i32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE attempts SET audio_pos_ms = $2 WHERE id = $1")
        .bind(id)
        .bind(position_ms)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A moment `ms` after `at`, for the sweeper's cut-offs.
pub fn plus_ms(at: OffsetDateTime, ms: i64) -> OffsetDateTime {
    at + Duration::milliseconds(ms)
}
