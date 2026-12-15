//! Rows of the error log (one row per wrong answer, F09-R06). Every query carries `user_id`.

use common::taxonomy::Skill;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::StoreError;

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
