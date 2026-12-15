//! The inbox of answer corrections and what was done for each attempt. Every query on attempts
//! carries `user_id`: a correction by one learner never reaches another learner's attempt.

use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

pub const STATE_PENDING: &str = "pending";
pub const STATE_DONE: &str = "done";
pub const STATE_FAILED: &str = "failed";
pub const STATE_IGNORED: &str = "ignored";

pub const OUTCOME_REGRADED: &str = "regraded";
pub const OUTCOME_UNCHANGED: &str = "unchanged";

/// The snapshot of the attempt holds the question. Binds the question id as text.
macro_rules! snapshot_has_question {
    () => {
        "EXISTS (SELECT 1 FROM attempt_snapshots s WHERE s.attempt_id = a.id \
           AND s.content -> 'questions' @> jsonb_build_array(jsonb_build_object('id', $3::text)))"
    };
}

pub struct NewRequest<'a> {
    pub correction_id: Uuid,
    pub user_id: Uuid,
    pub version_id: Uuid,
    pub question_id: Uuid,
    pub state: &'a str,
    pub code: Option<&'a str>,
    pub now: OffsetDateTime,
}

/// Whether the request is new (`false`: this correction was received before).
pub async fn insert_request(
    conn: &mut PgConnection,
    request: &NewRequest<'_>,
) -> Result<bool, sqlx::Error> {
    let finished = (request.state != STATE_PENDING).then_some(request.now);
    let done = sqlx::query(
        "INSERT INTO regrade_requests (correction_id, user_id, version_id, question_id, state, \
         code, retry_at, received_at, finished_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8) \
         ON CONFLICT (correction_id) DO NOTHING",
    )
    .bind(request.correction_id)
    .bind(request.user_id)
    .bind(request.version_id)
    .bind(request.question_id)
    .bind(request.state)
    .bind(request.code)
    .bind(request.now)
    .bind(finished)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Request {
    pub correction_id: Uuid,
    pub user_id: Uuid,
    pub version_id: Uuid,
    pub question_id: Uuid,
    pub attempts: i32,
    pub after_attempt: Option<Uuid>,
}

/// Pending requests whose time has come, oldest first.
pub async fn due(
    pool: &PgPool,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Request>, sqlx::Error> {
    sqlx::query_as(
        "SELECT correction_id, user_id, version_id, question_id, attempts, after_attempt \
         FROM regrade_requests WHERE state = 'pending' AND retry_at <= $1 \
         ORDER BY retry_at, correction_id LIMIT $2",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// The learner has an attempt of the version, with the question, that waits for its first grade.
pub async fn grading_pending(pool: &PgPool, request: &Request) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM attempts a WHERE a.user_id = $1 AND a.version_id = $2 \
           AND a.state IN ('submitted', 'expired') AND a.started_at IS NOT NULL AND ",
        snapshot_has_question!(),
        ")"
    ))
    .bind(request.user_id)
    .bind(request.version_id)
    .bind(request.question_id.to_string())
    .fetch_one(pool)
    .await
}

/// Graded attempts of the learner, of the version, with the question, not yet looked at for
/// this correction, after the cursor, by id.
pub async fn candidates(
    pool: &PgPool,
    request: &Request,
    limit: i64,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(concat!(
        "SELECT a.id FROM attempts a WHERE a.user_id = $1 AND a.version_id = $2 \
           AND a.state = 'graded' AND ($4::uuid IS NULL OR a.id > $4) AND ",
        snapshot_has_question!(),
        " AND NOT EXISTS (SELECT 1 FROM attempt_regrades r \
                           WHERE r.attempt_id = a.id AND r.correction_id = $5) \
         ORDER BY a.id LIMIT $6"
    ))
    .bind(request.user_id)
    .bind(request.version_id)
    .bind(request.question_id.to_string())
    .bind(request.after_attempt)
    .bind(request.correction_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// Keeps the request pending, to be looked at again at `retry_at`.
pub async fn postpone(
    pool: &PgPool,
    correction_id: Uuid,
    attempts: i32,
    retry_at: OffsetDateTime,
    after_attempt: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE regrade_requests SET attempts = $2, retry_at = $3, after_attempt = $4 \
         WHERE correction_id = $1 AND state = 'pending'",
    )
    .bind(correction_id)
    .bind(attempts)
    .bind(retry_at)
    .bind(after_attempt)
    .execute(pool)
    .await?;
    Ok(())
}

/// Ends the request: `done` or `failed`.
pub async fn finish(
    pool: &PgPool,
    correction_id: Uuid,
    state: &str,
    code: Option<&str>,
    attempts: i32,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE regrade_requests SET state = $2, code = $3, attempts = $4, finished_at = $5 \
         WHERE correction_id = $1 AND state = 'pending'",
    )
    .bind(correction_id)
    .bind(state)
    .bind(code)
    .bind(attempts)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn attempt_seen(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    correction_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM attempt_regrades WHERE attempt_id = $1 AND correction_id = $2)",
    )
    .bind(attempt_id)
    .bind(correction_id)
    .fetch_one(conn)
    .await
}

/// Whether the row was written (`false`: another worker was first).
pub async fn record_attempt(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    correction_id: Uuid,
    outcome: &str,
    grade_version: Option<i32>,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO attempt_regrades (attempt_id, correction_id, outcome, grade_version, \
         created_at) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (attempt_id, correction_id) DO NOTHING",
    )
    .bind(attempt_id)
    .bind(correction_id)
    .bind(outcome)
    .bind(grade_version)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}
