//! A person's own correction of an answer (F01-R08). The `answers` table is append-only: a
//! correction marks the person's earlier `user` row superseded and adds a new one. Nobody
//! else's row is read or changed.

use common::events::{EnqueueError, NewEvent, Outbox};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use crate::domain::answers::Source;
use crate::domain::overrides::Override;

pub const CORRECTED_EVENT: &str = "content.answer.corrected.v1";

/// A question of a finished test of the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
pub struct QuestionRef {
    pub question_id: Uuid,
    pub version_id: Uuid,
    /// The number of the section version the question belongs to.
    pub version: i32,
    /// The question is one of an "in either order" group.
    pub in_answer_group: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum OverrideError {
    #[error("the person has no correction on this question")]
    NothingToRemove,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("event error: {0}")]
    Event(#[from] EnqueueError),
}

const FIND_QUESTION: &str = "SELECT q.id AS question_id, v.id AS version_id, v.number AS version, \
     EXISTS (SELECT 1 FROM answer_groups g WHERE g.section_version_id = v.id \
             AND q.number = ANY (g.questions)) AS in_answer_group \
     FROM questions q \
     JOIN section_versions v ON v.id = q.section_version_id \
     JOIN sections s ON s.id = v.section_id \
     JOIN tests t ON t.id = s.test_id \
     WHERE q.id = $2 AND t.owner_id = $1 AND t.state = 'complete' AND t.deleted_at IS NULL \
       AND t.withdrawn_at IS NULL AND v.state = 'complete'";

/// The question, when it is in a finished test of `caller` that is not deleted or withdrawn.
/// Someone else's question and one that does not exist are the same.
pub async fn find_question(
    pool: &PgPool,
    caller: Uuid,
    question_id: Uuid,
) -> Result<Option<QuestionRef>, sqlx::Error> {
    sqlx::query_as(FIND_QUESTION)
        .bind(caller)
        .bind(question_id)
        .fetch_optional(pool)
        .await
}

fn corrected(
    outbox_user: Uuid,
    question: &QuestionRef,
    correction_id: Uuid,
) -> (Value, Option<Uuid>) {
    (
        json!({
            "correction_id": correction_id,
            "question_id": question.question_id,
            "version": question.version,
            "version_id": question.version_id,
            "scope": "user",
            "user_id": outbox_user,
        }),
        Some(outbox_user),
    )
}

async fn emit(
    tx: &mut Transaction<'_, Postgres>,
    outbox: &Outbox,
    caller: Uuid,
    question: &QuestionRef,
    correction_id: Uuid,
) -> Result<(), EnqueueError> {
    let (payload, user_id) = corrected(caller, question, correction_id);
    outbox
        .enqueue(
            tx,
            NewEvent {
                name: CORRECTED_EVENT.to_owned(),
                payload,
                user_id,
                trace_id: common::trace::current(),
            },
        )
        .await?;
    Ok(())
}

/// Serialises the corrections of one question: two at once cannot both be the current one.
async fn lock_question(
    tx: &mut Transaction<'_, Postgres>,
    question: &QuestionRef,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT id FROM questions WHERE id = $1 FOR UPDATE")
        .bind(question.question_id)
        .fetch_one(&mut **tx)
        .await?;
    Ok(())
}

async fn supersede(
    tx: &mut Transaction<'_, Postgres>,
    question: &QuestionRef,
    caller: Uuid,
    now: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE answers SET superseded_at = $3 WHERE question_id = $1 AND source = 'user' \
         AND created_by = $2 AND superseded_at IS NULL",
    )
    .bind(question.question_id)
    .bind(caller)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(done.rows_affected())
}

/// The caller's correction becomes `change`; the earlier one stays in the history. The event
/// is written in the same transaction. Returns the id of the correction.
pub async fn put_override(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    outbox: &Outbox,
    caller: Uuid,
    question: &QuestionRef,
    change: &Override,
) -> Result<Uuid, OverrideError> {
    lock_question(tx, question).await?;
    supersede(tx, question, caller, ctx.now).await?;
    let correction_id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO answers (id, question_id, source, accepted, note, answer_group_id, \
         created_by, created_at) VALUES ($1, $2, $3, $4, $5, NULL, $6, $7)",
    )
    .bind(correction_id)
    .bind(question.question_id)
    .bind(Source::User.as_str())
    .bind(json!(change.accepted))
    .bind(change.note.as_deref())
    .bind(caller)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    emit(tx, outbox, caller, question, correction_id).await?;
    Ok(correction_id)
}

/// The caller's correction is replaced by nothing: the original (or the AI) answer counts again.
pub async fn remove_override(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    outbox: &Outbox,
    caller: Uuid,
    question: &QuestionRef,
) -> Result<Uuid, OverrideError> {
    lock_question(tx, question).await?;
    if supersede(tx, question, caller, ctx.now).await? == 0 {
        return Err(OverrideError::NothingToRemove);
    }
    let correction_id = ctx.ids.next_id();
    emit(tx, outbox, caller, question, correction_id).await?;
    Ok(correction_id)
}

/// One row of the history of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub source: Source,
    pub accepted: Vec<String>,
    pub note: Option<String>,
    pub created_at: OffsetDateTime,
    pub superseded_at: Option<OffsetDateTime>,
    pub mine: bool,
}

#[derive(sqlx::FromRow)]
struct RawHistory {
    source: String,
    accepted: Value,
    note: Option<String>,
    created_by: Option<Uuid>,
    created_at: OffsetDateTime,
    superseded_at: Option<OffsetDateTime>,
}

/// Every answer of the question, newest first: the original and AI answers and the caller's own
/// corrections. Another person's correction is never listed.
pub async fn history(
    pool: &PgPool,
    caller: Uuid,
    question: &QuestionRef,
) -> Result<Vec<HistoryRow>, sqlx::Error> {
    let rows: Vec<RawHistory> = sqlx::query_as(
        "SELECT source, accepted, note, created_by, created_at, superseded_at FROM answers \
         WHERE question_id = $1 AND (source <> 'user' OR created_by = $2) \
         ORDER BY created_at DESC, id DESC",
    )
    .bind(question.question_id)
    .bind(caller)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let source = Source::parse(&row.source)?;
            Some(HistoryRow {
                source,
                accepted: serde_json::from_value(row.accepted).ok()?,
                note: row.note,
                created_at: row.created_at,
                superseded_at: row.superseded_at,
                mine: source == Source::User && row.created_by == Some(caller),
            })
        })
        .collect())
}
