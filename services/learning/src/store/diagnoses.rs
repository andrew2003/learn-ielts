//! Diagnoses of wrong answers and the rows the diagnosis calls read. Every query carries
//! `user_id`. `user_answer` and the keys are the learner's own data and are never logged.

use std::collections::HashSet;

use serde_json::Value;
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

/// A row of the error log as the diagnosis calls need it.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub id: Uuid,
    pub pattern_id: Option<Uuid>,
    pub question_id: Uuid,
    pub question_number: i32,
    pub part: Option<i16>,
    pub question_type: Option<String>,
    pub given: Option<Value>,
    pub correct: Option<Value>,
    pub cause: Option<String>,
    pub occurred_at: OffsetDateTime,
    pub removed: bool,
    pub excluded_reason: Option<String>,
    /// How many other counted errors of the same type the learner made since `since`.
    pub others_recent: i64,
    pub pattern_status: Option<String>,
}

/// The rows of one attempt, with what the queue order needs, in one query.
pub async fn of_attempt(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
    since: OffsetDateTime,
) -> Result<Vec<Instance>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT i.id, i.pattern_id, i.question_id, i.question_number, i.part, i.question_type, \
         i.given, i.correct, i.cause, i.occurred_at, i.removed_at IS NOT NULL AS removed, \
         i.excluded_reason, p.status AS pattern_status, \
         (SELECT count(*) FROM error_instances o WHERE o.user_id = i.user_id \
            AND o.skill = i.skill AND COALESCE(o.question_type, 'other') = COALESCE(i.question_type, 'other') \
            AND o.id <> i.id AND ",
        crate::counted_sql!(),
        " AND o.occurred_at >= $3) AS others_recent \
         FROM error_instances i LEFT JOIN error_patterns p ON p.id = i.pattern_id AND p.user_id = i.user_id \
         WHERE i.user_id = $1 AND i.attempt_id = $2 ORDER BY i.question_number"
    ))
    .bind(user_id)
    .bind(attempt_id)
    .bind(since)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Instance {
                id: row.try_get("id")?,
                pattern_id: row.try_get("pattern_id")?,
                question_id: row.try_get("question_id")?,
                question_number: row.try_get("question_number")?,
                part: row.try_get("part")?,
                question_type: row.try_get("question_type")?,
                given: row.try_get("given")?,
                correct: row.try_get("correct")?,
                cause: row.try_get("cause")?,
                occurred_at: row.try_get("occurred_at")?,
                removed: row.try_get("removed")?,
                excluded_reason: row.try_get("excluded_reason")?,
                others_recent: row.try_get("others_recent")?,
                pattern_status: row.try_get("pattern_status")?,
            })
        })
        .collect()
}

/// The questions of the attempt the learner already diagnosed.
pub async fn done_questions(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
) -> Result<HashSet<Uuid>, StoreError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT unnest(question_ids) FROM diagnoses WHERE user_id = $1 AND attempt_id = $2",
    )
    .bind(user_id)
    .bind(attempt_id)
    .fetch_all(conn)
    .await?;
    Ok(ids.into_iter().collect())
}

/// A diagnosis as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub id: Uuid,
    pub attempt_id: Uuid,
    pub question_ids: Vec<Uuid>,
    pub user_answer: Option<Value>,
    pub replays: i32,
    pub speed: f64,
    pub transcript_shown_after: Option<i32>,
    pub keyword_checks: Value,
    pub system_cause: Option<String>,
    pub final_cause: String,
    pub blank_reason: Option<String>,
    pub guessed: bool,
    pub fix: Option<Value>,
    pub duration_ms: i32,
    pub created_at: OffsetDateTime,
}

fn stored_from(row: &sqlx::postgres::PgRow) -> Result<Stored, StoreError> {
    Ok(Stored {
        id: row.try_get("id")?,
        attempt_id: row.try_get("attempt_id")?,
        question_ids: row.try_get("question_ids")?,
        user_answer: row.try_get("user_answer")?,
        replays: row.try_get("replays")?,
        speed: row.try_get("speed")?,
        transcript_shown_after: row.try_get("transcript_shown_after")?,
        keyword_checks: row.try_get("keyword_checks")?,
        system_cause: row.try_get("system_cause")?,
        final_cause: row.try_get("final_cause")?,
        blank_reason: row.try_get("blank_reason")?,
        guessed: row.try_get("guessed")?,
        fix: row.try_get("fix")?,
        duration_ms: row.try_get("duration_ms")?,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn by_op(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
) -> Result<Option<Stored>, StoreError> {
    let row = sqlx::query(
        "SELECT id, attempt_id, question_ids, user_answer, replays, \
         speed::float8 AS speed, transcript_shown_after, keyword_checks, system_cause, \
         final_cause, blank_reason, guessed, fix, duration_ms, created_at \
         FROM diagnoses WHERE user_id = $1 AND op_id = $2",
    )
    .bind(user_id)
    .bind(op_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(stored_from).transpose()
}

/// The newest diagnosis of a question.
pub async fn latest_of_question(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
    question_id: Uuid,
) -> Result<Option<Stored>, StoreError> {
    let row = sqlx::query(
        "SELECT id, attempt_id, question_ids, user_answer, replays, speed::float8 AS speed, \
         transcript_shown_after, keyword_checks, system_cause, final_cause, blank_reason, \
         guessed, fix, duration_ms, created_at FROM diagnoses \
         WHERE user_id = $1 AND attempt_id = $2 AND $3 = ANY (question_ids) \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(attempt_id)
    .bind(question_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(stored_from).transpose()
}

pub struct NewDiagnosis<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub attempt_id: Uuid,
    pub question_ids: &'a [Uuid],
    pub op_id: Uuid,
    pub user_answer: Option<&'a Value>,
    pub replays: i32,
    pub speed: f64,
    pub transcript_shown_after: Option<i32>,
    pub keyword_checks: &'a Value,
    pub system_cause: Option<&'a str>,
    pub final_cause: &'a str,
    pub blank_reason: Option<&'a str>,
    pub guessed: bool,
    pub fix: Option<&'a Value>,
    pub duration_ms: i32,
    pub now: OffsetDateTime,
}

/// `false` when this learner used the `op_id` already: nothing is written.
pub async fn insert(conn: &mut PgConnection, row: &NewDiagnosis<'_>) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO diagnoses (id, user_id, attempt_id, question_ids, op_id, user_answer, \
         replays, speed, transcript_shown_after, keyword_checks, system_cause, final_cause, \
         blank_reason, guessed, fix, duration_ms, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::float8::numeric, $9, $10, $11, $12, $13, $14, \
         $15, $16, $17) ON CONFLICT (user_id, op_id) DO NOTHING",
    )
    .bind(row.id)
    .bind(row.user_id)
    .bind(row.attempt_id)
    .bind(row.question_ids)
    .bind(row.op_id)
    .bind(row.user_answer)
    .bind(row.replays)
    .bind(row.speed)
    .bind(row.transcript_shown_after)
    .bind(row.keyword_checks)
    .bind(row.system_cause)
    .bind(row.final_cause)
    .bind(row.blank_reason)
    .bind(row.guessed)
    .bind(row.fix)
    .bind(row.duration_ms)
    .bind(row.now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}
