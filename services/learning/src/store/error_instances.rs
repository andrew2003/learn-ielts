//! Rows of the error log (one row per wrong answer, F09-R06). Every query carries `user_id`.

use common::taxonomy::Skill;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use crate::errors::view::InstanceView;

/// The identity of an error row and its current cause. The learner's answer and the key stay
/// in the table and are read only by the calls that need them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorInstance {
    pub id: Uuid,
    pub user_id: Uuid,
    pub pattern_id: Option<Uuid>,
    pub skill: Skill,
    pub attempt_id: Uuid,
    pub question_id: Uuid,
    pub question_number: i32,
    /// Shape-checked by the database, not looked up in the list: an old code stays readable.
    pub cause: Option<String>,
}

/// The row of this learner, or `None` for a missing id and for another learner's id alike.
pub async fn get_owned(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<ErrorInstance>, StoreError> {
    let row = sqlx::query(
        "SELECT id, user_id, pattern_id, skill, attempt_id, question_id, question_number, cause \
         FROM error_instances WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let skill: String = row.try_get("skill")?;
    Ok(Some(ErrorInstance {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        pattern_id: row.try_get("pattern_id")?,
        skill: Skill::parse(&skill).ok_or(StoreError::Corrupt)?,
        attempt_id: row.try_get("attempt_id")?,
        question_id: row.try_get("question_id")?,
        question_number: row.try_get("question_number")?,
        cause: row.try_get("cause")?,
    }))
}

/// What decides whether a wrong answer becomes a word card. `correct` is the key: never logged.
pub struct WordFacts {
    pub attempt_id: Uuid,
    pub question_id: Uuid,
    pub section_id: Uuid,
    pub cause: Option<String>,
    pub correct: Vec<String>,
    pub counted: bool,
}

pub async fn word_facts(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<WordFacts>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT attempt_id, question_id, section_id, cause, correct, ",
        crate::counted_sql!(),
        " AS counted FROM error_instances WHERE user_id = $1 AND id = $2"
    ))
    .bind(user_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let correct: Value = row.try_get("correct")?;
    Ok(Some(WordFacts {
        attempt_id: row.try_get("attempt_id")?,
        question_id: row.try_get("question_id")?,
        section_id: row.try_get("section_id")?,
        cause: row.try_get("cause")?,
        correct: serde_json::from_value(correct).map_err(|_| StoreError::Corrupt)?,
        counted: row.try_get("counted")?,
    }))
}

/// A row to write for a wrong answer of a graded attempt.
pub struct NewRow<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub skill: &'a str,
    pub mode: &'a str,
    pub attempt_id: Uuid,
    pub question_id: Uuid,
    pub question_number: i32,
    pub part: i32,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub question_type: Option<&'a str>,
    pub given: &'a Value,
    pub correct: &'a [String],
    pub type_question_count: Option<i16>,
    pub suggested_cause: Option<&'a str>,
    pub cause: Option<&'a str>,
    pub excluded_reason: Option<&'a str>,
    pub occurred_at: OffsetDateTime,
    pub now: OffsetDateTime,
}

/// Whether a row was written: a question that has its row already is left as it is.
pub async fn insert(conn: &mut PgConnection, row: &NewRow<'_>) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO error_instances (id, user_id, skill, attempt_id, question_id, \
         question_number, part, test_id, section_id, question_type, mode, given, correct, \
         type_question_count, suggested_cause, cause, cause_by, excluded_reason, occurred_at, \
         created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, \
         'system', $17, $18, $19, $19) \
         ON CONFLICT (attempt_id, question_id) DO NOTHING",
    )
    .bind(row.id)
    .bind(row.user_id)
    .bind(row.skill)
    .bind(row.attempt_id)
    .bind(row.question_id)
    .bind(row.question_number)
    .bind(i16::try_from(row.part).ok())
    .bind(row.test_id)
    .bind(row.section_id)
    .bind(row.question_type)
    .bind(row.mode)
    .bind(row.given)
    .bind(serde_json::json!(row.correct))
    .bind(row.type_question_count)
    .bind(row.suggested_cause)
    .bind(row.cause)
    .bind(row.excluded_reason)
    .bind(row.occurred_at)
    .bind(row.now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// What the applier needs of an existing row of an attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptRow {
    pub id: Uuid,
    pub question_id: Uuid,
    pub removed: bool,
    pub excluded_reason: Option<String>,
}

pub async fn of_attempt(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
) -> Result<Vec<AttemptRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, question_id, removed_at IS NOT NULL AS removed, excluded_reason \
         FROM error_instances WHERE user_id = $1 AND attempt_id = $2",
    )
    .bind(user_id)
    .bind(attempt_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(AttemptRow {
                id: row.try_get("id")?,
                question_id: row.try_get("question_id")?,
                removed: row.try_get("removed")?,
                excluded_reason: row.try_get("excluded_reason")?,
            })
        })
        .collect()
}

pub async fn set_pattern(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    pattern_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET pattern_id = $3, updated_at = $4 \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(pattern_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The answer and the key of the newest grade. `cause`, `cause_by` and `disputed_at` stay.
pub async fn rewrite_answers(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    given: &Value,
    correct: &[String],
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET given = $3, correct = $4, updated_at = $5 \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(given)
    .bind(serde_json::json!(correct))
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The question is right after a regrade: the row leaves the statistics and stays.
pub async fn remove_regraded(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET removed_at = $3, removed_reason = 'REGRADED_CORRECT', \
         updated_at = $3 WHERE user_id = $1 AND id = $2 AND removed_at IS NULL",
    )
    .bind(user_id)
    .bind(id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn restore(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET removed_at = NULL, removed_reason = NULL, updated_at = $3 \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Lifts the exclusion `AI_UNREVIEWED` (the key was reviewed and the question is still wrong).
pub async fn lift_unreviewed(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    clear_exclusion_of(conn, user_id, id, "AI_UNREVIEWED", now).await?;
    Ok(())
}

/// What is needed to put a row in its pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternFacts {
    pub skill: String,
    pub question_type: Option<String>,
    pub cause: Option<String>,
    pub excluded_reason: Option<String>,
    pub mode: String,
    pub occurred_at: OffsetDateTime,
}

pub async fn pattern_facts(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<PatternFacts>, StoreError> {
    let row = sqlx::query(
        "SELECT skill, question_type, cause, excluded_reason, mode, occurred_at \
         FROM error_instances WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(PatternFacts {
            skill: row.try_get("skill")?,
            question_type: row.try_get("question_type")?,
            cause: row.try_get("cause")?,
            excluded_reason: row.try_get("excluded_reason")?,
            mode: row.try_get("mode")?,
            occurred_at: row.try_get("occurred_at")?,
        })
    })
    .transpose()
}

/// Leaves a row out of the numbers for `reason` (`POOR_AUDIO`, `REPORTED_WRONG`). Writes only
/// when no other reason is set. `false` when the row is not this learner's or has another reason.
pub async fn exclude(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "UPDATE error_instances SET excluded_reason = $3, updated_at = $4 \
         WHERE user_id = $1 AND id = $2 AND (excluded_reason IS NULL OR excluded_reason = $3)",
    )
    .bind(user_id)
    .bind(id)
    .bind(reason)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Takes `reason` away, only when it is the one set.
pub async fn clear_exclusion(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    clear_exclusion_of(conn, user_id, id, reason, now).await
}

async fn clear_exclusion_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "UPDATE error_instances SET excluded_reason = NULL, updated_at = $4 \
         WHERE user_id = $1 AND id = $2 AND excluded_reason = $3",
    )
    .bind(user_id)
    .bind(id)
    .bind(reason)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The learner says the machine's marking is wrong. Repeating changes nothing.
pub async fn set_disputed(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "UPDATE error_instances SET disputed_at = COALESCE(disputed_at, $3), \
         updated_at = CASE WHEN disputed_at IS NULL THEN $3 ELSE updated_at END \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn clear_disputed(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "UPDATE error_instances SET disputed_at = NULL, \
         updated_at = CASE WHEN disputed_at IS NOT NULL THEN $3 ELSE updated_at END \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The row as the contract shows it, of this learner only.
pub async fn view_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<InstanceView>, StoreError> {
    let row = sqlx::query(
        "SELECT id, pattern_id, skill, attempt_id, question_id, question_number, part, \
         section_id, question_type, mode, cause, suggested_cause, cause_by, code, \
         excluded_reason, disputed_at IS NOT NULL AS disputed, removed_reason, occurred_at, \
         given, correct FROM error_instances WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| view_from(&row)).transpose()
}

pub fn view_from(row: &sqlx::postgres::PgRow) -> Result<InstanceView, StoreError> {
    Ok(InstanceView {
        id: row.try_get("id")?,
        pattern_id: row.try_get("pattern_id")?,
        skill: row.try_get("skill")?,
        attempt_id: row.try_get("attempt_id")?,
        question_id: row.try_get("question_id")?,
        question_number: row.try_get("question_number")?,
        part: row.try_get("part")?,
        section_id: row.try_get("section_id")?,
        question_type: row.try_get("question_type")?,
        mode: row.try_get("mode")?,
        cause: row.try_get("cause")?,
        suggested_cause: row.try_get("suggested_cause")?,
        cause_by: row.try_get("cause_by")?,
        code: row.try_get("code")?,
        excluded_reason: row.try_get("excluded_reason")?,
        disputed: row.try_get("disputed")?,
        removed_reason: row.try_get("removed_reason")?,
        occurred_at: row.try_get("occurred_at")?,
        given: row.try_get("given")?,
        correct: row.try_get("correct")?,
    })
}

/// The learner chose the cause: it wins over the machine's. `suggested` is what the machine
/// suggested at the time.
pub async fn set_user_cause(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    suggested: Option<&str>,
    cause: &str,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET suggested_cause = COALESCE($3, suggested_cause), cause = $4, \
         cause_by = 'user', updated_at = $5 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(suggested)
    .bind(cause)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The learner chose the code of the error: it wins over the machine's.
pub async fn set_user_code(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    code: &str,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET code = $3, cause_by = 'user', updated_at = $4 \
         WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(id)
    .bind(code)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// "I guessed": not an error (F03-R10). The row stays, out of the numbers.
pub async fn mark_guessed(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    suggested: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_instances SET excluded_reason = 'GUESSED', \
         suggested_cause = COALESCE($3, suggested_cause), updated_at = $4 \
         WHERE user_id = $1 AND id = $2 AND excluded_reason IS NULL",
    )
    .bind(user_id)
    .bind(id)
    .bind(suggested)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Counted errors of one day that share skill, code and cause.
#[derive(Debug, sqlx::FromRow)]
pub struct DailyCount {
    pub day: Date,
    pub skill: String,
    pub code: String,
    pub cause: String,
    pub count: i64,
}

/// The counted errors of the days after `after` in the learner's zone, newest day first.
pub async fn daily_counts(
    conn: &mut PgConnection,
    user_id: Uuid,
    tz: &str,
    after: Date,
    limit: i64,
) -> Result<Vec<DailyCount>, StoreError> {
    let sql = concat!(
        "SELECT (occurred_at AT TIME ZONE $2)::date AS day, skill, \
         COALESCE(code, upper(question_type), 'OTHER') AS code, \
         COALESCE(cause, 'NEEDS_CHECK') AS cause, count(*) AS count \
         FROM error_instances WHERE user_id = $1 AND (occurred_at AT TIME ZONE $2)::date > $3 \
         AND ",
        crate::counted_sql!(),
        " GROUP BY 1, 2, 3, 4 ORDER BY 1 DESC, 2, 3, 4 LIMIT $4"
    );
    Ok(sqlx::query_as(sql)
        .bind(user_id)
        .bind(tz)
        .bind(after)
        .bind(limit)
        .fetch_all(conn)
        .await?)
}
