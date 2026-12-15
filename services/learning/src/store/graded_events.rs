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
