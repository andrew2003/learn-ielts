//! Right answers of graded attempts, kept without any answer text (the denominator of the error
//! rate, and "right again" for the error patterns). Every query carries `user_id`.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

pub struct NewRight<'a> {
    pub attempt_id: Uuid,
    pub question_id: Uuid,
    pub user_id: Uuid,
    pub skill: &'a str,
    pub mode: &'a str,
    pub code: &'a str,
    pub question_type: &'a str,
    pub occurred_at: OffsetDateTime,
}

/// Writes the row unless it is there.
pub async fn insert(conn: &mut PgConnection, right: &NewRight<'_>) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO correct_answers (attempt_id, question_id, user_id, skill, mode, code, \
         question_type, occurred_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (attempt_id, question_id) DO NOTHING",
    )
    .bind(right.attempt_id)
    .bind(right.question_id)
    .bind(right.user_id)
    .bind(right.skill)
    .bind(right.mode)
    .bind(right.code)
    .bind(right.question_type)
    .bind(right.occurred_at)
    .execute(conn)
    .await?;
    Ok(())
}

/// The question is wrong again: it is not a right answer any more.
pub async fn delete(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
    question_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "DELETE FROM correct_answers WHERE user_id = $1 AND attempt_id = $2 AND question_id = $3",
    )
    .bind(user_id)
    .bind(attempt_id)
    .bind(question_id)
    .execute(conn)
    .await?;
    Ok(())
}
