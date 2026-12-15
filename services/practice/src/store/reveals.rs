//! The questions of a practice attempt the server already told correct or wrong for. A row is
//! written once and never changed; the question's answer is frozen from then on.

use serde_json::Value;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::snapshots;
use crate::store::attempts::AttemptRow;

/// What `reveal` tells about one question. Never a key or an accepted answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revealed {
    pub question_id: Uuid,
    pub number: u32,
    pub answered: bool,
    pub correct: Option<bool>,
}

impl Revealed {
    pub fn to_value(self) -> Value {
        let mut body = serde_json::json!({
            "question_id": self.question_id,
            "number": self.number,
            "answered": self.answered,
        });
        if let (Some(correct), Some(map)) = (self.correct, body.as_object_mut()) {
            map.insert("correct".to_owned(), Value::Bool(correct));
        }
        body
    }
}

#[derive(sqlx::FromRow)]
struct StoredReveal {
    question_id: Uuid,
    answered: bool,
    correct: Option<bool>,
}

/// Writes a reveal. A question that was revealed before keeps its first value.
pub async fn insert(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    question_id: Uuid,
    correct: bool,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO attempt_reveals (attempt_id, question_id, answered, correct, revealed_at) \
         VALUES ($1, $2, true, $3, $4) ON CONFLICT (attempt_id, question_id) DO NOTHING",
    )
    .bind(attempt_id)
    .bind(question_id)
    .bind(correct)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Every revealed question of the attempt, in number order.
pub async fn all(conn: &mut PgConnection, attempt_id: Uuid) -> Result<Vec<Revealed>, sqlx::Error> {
    let rows: Vec<StoredReveal> = sqlx::query_as(
        "SELECT question_id, answered, correct FROM attempt_reveals WHERE attempt_id = $1",
    )
    .bind(attempt_id)
    .fetch_all(&mut *conn)
    .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let Some(snapshot) = snapshots::get(conn, attempt_id).await? else {
        return Ok(Vec::new());
    };
    let mut found: Vec<Revealed> = rows
        .into_iter()
        .filter_map(|row| {
            let number = snapshot
                .questions
                .iter()
                .find(|question| question.id == row.question_id)?
                .number;
            Some(Revealed {
                question_id: row.question_id,
                number,
                answered: row.answered,
                correct: row.correct,
            })
        })
        .collect();
    found.sort_by_key(|item| item.number);
    Ok(found)
}

/// The reveals a status shows: none for an exam attempt.
pub async fn of_row(
    conn: &mut PgConnection,
    row: &AttemptRow,
) -> Result<Vec<Revealed>, sqlx::Error> {
    if row.mode == "practice" {
        all(conn, row.id).await
    } else {
        Ok(Vec::new())
    }
}
