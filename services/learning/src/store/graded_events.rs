//! The inbox of grading events. Rows are only added; `applied_at` is set once by the code that
//! makes error rows from the event.

use common::taxonomy::Skill;
use serde::Deserialize;
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Exam,
    Practice,
}

impl Mode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exam => "exam",
            Self::Practice => "practice",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "exam" => Some(Self::Exam),
            "practice" => Some(Self::Practice),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Graded,
    Regraded,
}

impl Kind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Graded => "graded",
            Self::Regraded => "regraded",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "graded" => Some(Self::Graded),
            "regraded" => Some(Self::Regraded),
            _ => None,
        }
    }
}

/// One grading event as kept. Holds no answers, keys or text of the learner.
#[derive(Debug, Clone, PartialEq)]
pub struct GradedEvent {
    pub event_id: Uuid,
    pub kind: Kind,
    pub attempt_id: Uuid,
    pub user_id: Uuid,
    pub grade_version: i32,
    pub correction_id: Option<Uuid>,
    pub skill: Skill,
    pub mode: Mode,
    pub section_ids: Vec<Uuid>,
    pub raw: i32,
    pub band: Option<f64>,
    pub flags: Vec<String>,
    pub wrong_question_ids: Vec<Uuid>,
    pub occurred_at: OffsetDateTime,
    pub received_at: OffsetDateTime,
}

/// Whether a row was written. `false` when this event, or this grade of this attempt, is
/// already there: a replay changes nothing.
pub async fn insert(conn: &mut PgConnection, event: &GradedEvent) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO graded_events (event_id, kind, attempt_id, user_id, grade_version, \
         correction_id, skill, mode, section_ids, raw, band, flags, wrong_question_ids, \
         occurred_at, received_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, ROUND($11::float8::numeric, 1), $12, \
         $13, $14, $15) \
         ON CONFLICT DO NOTHING",
    )
    .bind(event.event_id)
    .bind(event.kind.as_str())
    .bind(event.attempt_id)
    .bind(event.user_id)
    .bind(event.grade_version)
    .bind(event.correction_id)
    .bind(event.skill.as_str())
    .bind(event.mode.as_str())
    .bind(&event.section_ids)
    .bind(event.raw)
    .bind(event.band)
    .bind(&event.flags)
    .bind(&event.wrong_question_ids)
    .bind(event.occurred_at)
    .bind(event.received_at)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Events nobody applied yet, oldest first. This is the one read that is not about a single
/// learner: the code that applies them works through the whole inbox and uses each row's own
/// `user_id`.
pub async fn pending(conn: &mut PgConnection, limit: i64) -> Result<Vec<GradedEvent>, StoreError> {
    let rows = sqlx::query(
        "SELECT event_id, kind, attempt_id, user_id, grade_version, correction_id, skill, mode, \
         section_ids, raw, band::float8 AS band, flags, wrong_question_ids, occurred_at, \
         received_at \
         FROM graded_events WHERE applied_at IS NULL ORDER BY received_at, event_id LIMIT $1",
    )
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let skill: String = row.try_get("skill")?;
            let mode: String = row.try_get("mode")?;
            Ok(GradedEvent {
                event_id: row.try_get("event_id")?,
                kind: Kind::parse(&kind).ok_or(StoreError::Corrupt)?,
                attempt_id: row.try_get("attempt_id")?,
                user_id: row.try_get("user_id")?,
                grade_version: row.try_get("grade_version")?,
                correction_id: row.try_get("correction_id")?,
                skill: Skill::parse(&skill).ok_or(StoreError::Corrupt)?,
                mode: Mode::parse(&mode).ok_or(StoreError::Corrupt)?,
                section_ids: row.try_get("section_ids")?,
                raw: row.try_get("raw")?,
                band: row.try_get("band")?,
                flags: row.try_get("flags")?,
                wrong_question_ids: row.try_get("wrong_question_ids")?,
                occurred_at: row.try_get("occurred_at")?,
                received_at: row.try_get("received_at")?,
            })
        })
        .collect()
}

fn row_to_event(row: &sqlx::postgres::PgRow) -> Result<GradedEvent, StoreError> {
    let kind: String = row.try_get("kind")?;
    let skill: String = row.try_get("skill")?;
    let mode: String = row.try_get("mode")?;
    Ok(GradedEvent {
        event_id: row.try_get("event_id")?,
        kind: Kind::parse(&kind).ok_or(StoreError::Corrupt)?,
        attempt_id: row.try_get("attempt_id")?,
        user_id: row.try_get("user_id")?,
        grade_version: row.try_get("grade_version")?,
        correction_id: row.try_get("correction_id")?,
        skill: Skill::parse(&skill).ok_or(StoreError::Corrupt)?,
        mode: Mode::parse(&mode).ok_or(StoreError::Corrupt)?,
        section_ids: row.try_get("section_ids")?,
        raw: row.try_get("raw")?,
        band: row.try_get("band")?,
        flags: row.try_get("flags")?,
        wrong_question_ids: row.try_get("wrong_question_ids")?,
        occurred_at: row.try_get("occurred_at")?,
        received_at: row.try_get("received_at")?,
    })
}

/// Events to apply now, oldest first: not applied, not waiting for a retry, and with no lower
/// grade of the same attempt still pending. Like `pending`, this reads the whole inbox.
pub async fn due(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<GradedEvent>, StoreError> {
    let rows = sqlx::query(
        "SELECT e.event_id, e.kind, e.attempt_id, e.user_id, e.grade_version, e.correction_id, \
         e.skill, e.mode, e.section_ids, e.raw, e.band::float8 AS band, e.flags, \
         e.wrong_question_ids, e.occurred_at, e.received_at \
         FROM graded_events e WHERE e.applied_at IS NULL \
         AND (e.apply_retry_at IS NULL OR e.apply_retry_at <= $1) \
         AND NOT EXISTS (SELECT 1 FROM graded_events o WHERE o.attempt_id = e.attempt_id \
             AND o.grade_version < e.grade_version AND o.applied_at IS NULL) \
         ORDER BY e.received_at, e.event_id LIMIT $2",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter().map(row_to_event).collect()
}
/// A higher grade of this attempt was applied already.
pub async fn superseded(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
    grade_version: i32,
) -> Result<bool, StoreError> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM graded_events WHERE user_id = $1 AND attempt_id = $2 \
         AND grade_version > $3 AND applied_at IS NOT NULL AND skipped_reason IS NULL)",
    )
    .bind(user_id)
    .bind(attempt_id)
    .bind(grade_version)
    .fetch_one(conn)
    .await?;
    Ok(found)
}

/// Locks the row for this transaction and says whether it is still waiting to be applied.
pub async fn lock_pending(conn: &mut PgConnection, event_id: Uuid) -> Result<bool, StoreError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT event_id FROM graded_events WHERE event_id = $1 AND applied_at IS NULL FOR UPDATE",
    )
    .bind(event_id)
    .fetch_optional(conn)
    .await?;
    Ok(found.is_some())
}

/// Serialises the work on one attempt, across ticks and instances, until the transaction ends.
pub async fn lock_attempt(conn: &mut PgConnection, attempt_id: Uuid) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(attempt_id.to_string())
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn mark_applied(
    conn: &mut PgConnection,
    event_id: Uuid,
    now: OffsetDateTime,
    skipped_reason: Option<&str>,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE graded_events SET applied_at = $2, skipped_reason = $3, apply_retry_at = NULL \
         WHERE event_id = $1 AND applied_at IS NULL",
    )
    .bind(event_id)
    .bind(now)
    .bind(skipped_reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// Another failed try: counts it and sets the time of the next one.
pub async fn mark_failed(
    conn: &mut PgConnection,
    event_id: Uuid,
    retry_at: OffsetDateTime,
) -> Result<i32, StoreError> {
    let failures: i32 = sqlx::query_scalar(
        "UPDATE graded_events SET apply_failures = apply_failures + 1, apply_retry_at = $2 \
         WHERE event_id = $1 AND applied_at IS NULL RETURNING apply_failures",
    )
    .bind(event_id)
    .bind(retry_at)
    .fetch_one(conn)
    .await?;
    Ok(failures)
}

/// How many failed tries the row has had (for the back-off).
pub async fn failures(conn: &mut PgConnection, event_id: Uuid) -> Result<i32, StoreError> {
    let count: i32 =
        sqlx::query_scalar("SELECT apply_failures FROM graded_events WHERE event_id = $1")
            .bind(event_id)
            .fetch_one(conn)
            .await?;
    Ok(count)
}

/// The grade of this learner's attempt was turned into error rows (and was not skipped).
pub async fn is_applied(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
) -> Result<bool, StoreError> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM graded_events WHERE user_id = $1 AND attempt_id = $2 \
         AND applied_at IS NOT NULL AND skipped_reason IS NULL)",
    )
    .bind(user_id)
    .bind(attempt_id)
    .fetch_one(conn)
    .await?;
    Ok(found)
}
