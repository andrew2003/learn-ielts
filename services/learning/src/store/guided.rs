//! The guided listening sessions of a learner. Every query carries `user_id`. Words, positions
//! and results are never logged.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::guided::{Score, Step};

#[derive(Debug, Clone)]
pub struct GuidedRow {
    pub session_id: Uuid,
    pub test_id: Uuid,
    pub version_id: Uuid,
    pub section_id: Uuid,
    pub part: i32,
    pub step: Step,
    pub position_ms: i32,
    pub attempt_id: Option<Uuid>,
    pub keywords: Vec<String>,
    /// The `PlanReason` given when the session was made.
    pub reason: Value,
    pub finished: bool,
    pub result: Option<Score>,
    pub version: i32,
}

pub struct NewSession<'a> {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub test_id: Uuid,
    pub version_id: Uuid,
    pub section_id: Uuid,
    pub part: i32,
    pub keywords: &'a [String],
    pub reason: &'a Value,
}

macro_rules! columns {
    () => {
        "session_id, test_id, version_id, section_id, part, step, position_ms, attempt_id, \
         keywords, reason, state, result_correct, result_total, version"
    };
}

fn score_of(row: &PgRow) -> Result<Option<Score>, StoreError> {
    let correct: Option<i32> = row.try_get("result_correct")?;
    let total: Option<i32> = row.try_get("result_total")?;
    Ok(correct
        .zip(total)
        .map(|(correct, total)| Score { correct, total }))
}

fn row_of(row: &PgRow) -> Result<GuidedRow, StoreError> {
    let step: String = row.try_get("step")?;
    let state: String = row.try_get("state")?;
    let reason: Json<Value> = row.try_get("reason")?;
    Ok(GuidedRow {
        session_id: row.try_get("session_id")?,
        test_id: row.try_get("test_id")?,
        version_id: row.try_get("version_id")?,
        section_id: row.try_get("section_id")?,
        part: i32::from(row.try_get::<i16, _>("part")?),
        step: Step::parse(&step).ok_or_else(|| StoreError::Corrupt)?,
        position_ms: row.try_get("position_ms")?,
        attempt_id: row.try_get("attempt_id")?,
        keywords: row.try_get("keywords")?,
        reason: reason.0,
        finished: state == "finished",
        result: score_of(row)?,
        version: row.try_get("version")?,
    })
}

pub async fn find(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<GuidedRow>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM guided_sessions WHERE user_id = $1 AND session_id = $2"
    ))
    .bind(user_id)
    .bind(session_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(row_of).transpose()
}

/// Like [`find`], and the row is locked until the transaction ends.
pub async fn lock(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<GuidedRow>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM guided_sessions WHERE user_id = $1 AND session_id = $2 FOR UPDATE"
    ))
    .bind(user_id)
    .bind(session_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(row_of).transpose()
}

pub async fn open(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<GuidedRow>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM guided_sessions WHERE user_id = $1 AND state = 'open'"
    ))
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(row_of).transpose()
}

/// Makes an open session; `false` when the learner already has one.
pub async fn insert(
    conn: &mut PgConnection,
    new: &NewSession<'_>,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO guided_sessions (session_id, user_id, test_id, version_id, section_id, part, \
         step, position_ms, keywords, reason, state, version, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, 'keywords', 0, $7, $8, 'open', 1, $9, $9) \
         ON CONFLICT (user_id) WHERE state = 'open' DO NOTHING",
    )
    .bind(new.session_id)
    .bind(new.user_id)
    .bind(new.test_id)
    .bind(new.version_id)
    .bind(new.section_id)
    .bind(i16::try_from(new.part).unwrap_or(0))
    .bind(new.keywords)
    .bind(Json(new.reason))
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Stores the step, position, attempt, result and state of a changed session and raises its
/// version.
pub async fn save(
    conn: &mut PgConnection,
    user_id: Uuid,
    row: &GuidedRow,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE guided_sessions SET step = $3, position_ms = $4, attempt_id = $5, \
         result_correct = $6, result_total = $7, state = $8, \
         finished_at = CASE WHEN $8 = 'finished' THEN COALESCE(finished_at, $9) END, \
         version = version + 1, updated_at = $9 \
         WHERE user_id = $1 AND session_id = $2",
    )
    .bind(user_id)
    .bind(row.session_id)
    .bind(row.step.as_str())
    .bind(row.position_ms)
    .bind(row.attempt_id)
    .bind(row.result.map(|score| score.correct))
    .bind(row.result.map(|score| score.total))
    .bind(if row.finished { "finished" } else { "open" })
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Ends an open session that cannot be used any more, with no result.
pub async fn close(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE guided_sessions SET state = 'finished', finished_at = $3, updated_at = $3, \
         version = version + 1 WHERE user_id = $1 AND session_id = $2 AND state = 'open'",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Sessions with an attempt and no result yet, newest first: `(session, attempt, section, part)`.
pub async fn unsettled(
    conn: &mut PgConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<(Uuid, Uuid, Uuid, i16)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT session_id, attempt_id, section_id, part FROM guided_sessions \
         WHERE user_id = $1 AND attempt_id IS NOT NULL AND result_total IS NULL \
         ORDER BY created_at DESC, session_id DESC LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(conn)
    .await?)
}

/// Keeps the result of this attempt. The version is not raised: the learner changed nothing.
pub async fn set_result(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    attempt_id: Uuid,
    score: Score,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE guided_sessions SET result_correct = $4, result_total = $5 \
         WHERE user_id = $1 AND session_id = $2 AND attempt_id = $3 AND result_total IS NULL",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(attempt_id)
    .bind(score.correct)
    .bind(score.total)
    .execute(conn)
    .await?;
    Ok(())
}

/// `(part, result)` of every finished session that has one.
pub async fn finished_results(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<(i32, Score)>, StoreError> {
    let rows = sqlx::query(
        "SELECT part, result_correct, result_total FROM guided_sessions \
         WHERE user_id = $1 AND state = 'finished' AND result_total IS NOT NULL",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .filter_map(|row| {
            let part = row.try_get::<i16, _>("part").map(i32::from);
            match (part, score_of(row)) {
                (Ok(part), Ok(score)) => score.map(|score| Ok((part, score))),
                (Err(error), _) => Some(Err(error.into())),
                (_, Err(error)) => Some(Err(error)),
            }
        })
        .collect()
}

/// `(section, part)` the learner finished with an attempt: never offered again.
pub async fn used_parts(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<(Uuid, i16)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT section_id, part FROM guided_sessions \
         WHERE user_id = $1 AND state = 'finished' AND attempt_id IS NOT NULL",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?)
}

/// The result of the newest finished session other than this one that has a result.
pub async fn previous_result(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<Score>, StoreError> {
    let row = sqlx::query(
        "SELECT result_correct, result_total FROM guided_sessions \
         WHERE user_id = $1 AND session_id <> $2 AND state = 'finished' \
           AND result_total IS NOT NULL \
         ORDER BY finished_at DESC, session_id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(session_id)
    .fetch_optional(conn)
    .await?;
    match row {
        Some(row) => score_of(&row),
        None => Ok(None),
    }
}
