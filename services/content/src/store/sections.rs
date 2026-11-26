//! The draft section of an import: which draft the owner is looking at, the edits made to it
//! and the undo of the newest edit. A draft is found by the owner and the import, never by its
//! id alone, and every write holds the row lock of the version.

use common::problem::FieldError;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use super::Ctx;
use super::tree::{AnswerWrite, insert_answer};
use crate::domain::answers::Source;
use crate::domain::ops::{Op, OpKind};
use crate::domain::tree::Skill;

#[derive(Debug, thiserror::Error)]
pub enum SectionError {
    #[error("not found")]
    NotFound,
    #[error("the import has not reached the preview")]
    NotReady,
    #[error("the section changed since it was read")]
    PreconditionFailed,
    #[error("there is nothing to undo")]
    NothingToUndo,
    #[error("an operation cannot be applied")]
    Invalid(Vec<FieldError>),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draft {
    pub version_id: Uuid,
    pub revision: i32,
}

macro_rules! draft_query {
    ($tail:literal) => {
        concat!(
            "SELECT v.id, v.revision FROM section_versions v \
             JOIN sections s ON s.id = v.section_id \
             WHERE s.test_id = $1 AND s.skill = $2 AND v.import_id = $3 AND v.state = 'draft'",
            $tail
        )
    };
}

/// The test the owner is looking at: the one with the lowest number among the tests that still
/// have a draft of this import.
pub(super) async fn current_test(
    conn: &mut PgConnection,
    owner: Uuid,
    import_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT t.id FROM section_versions v \
         JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id \
         WHERE v.import_id = $1 AND v.state = 'draft' AND t.owner_id = $2 AND t.deleted_at IS NULL \
         ORDER BY t.number NULLS FIRST, t.created_at, t.id LIMIT 1",
    )
    .bind(import_id)
    .bind(owner)
    .fetch_optional(conn)
    .await
}

/// The draft of `skill` in the current test of the import: the test with the lowest number
/// among the drafts of this import. With `lock` the version row is locked for the rest of the
/// transaction and its values are the newest committed ones.
pub async fn find_draft(
    conn: &mut PgConnection,
    owner: Uuid,
    import_id: Uuid,
    skill: Skill,
    lock: bool,
) -> Result<Draft, SectionError> {
    let state: Option<String> = sqlx::query_scalar(
        "SELECT state FROM imports WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL",
    )
    .bind(import_id)
    .bind(owner)
    .fetch_optional(&mut *conn)
    .await?;
    let state = state.ok_or(SectionError::NotFound)?;
    let current = current_test(&mut *conn, owner, import_id).await?;
    let draft: Option<(Uuid, i32)> = match current {
        Some(test_id) if lock => {
            sqlx::query_as(draft_query!(" FOR UPDATE OF v"))
                .bind(test_id)
                .bind(skill.as_str())
                .bind(import_id)
                .fetch_optional(&mut *conn)
                .await?
        }
        Some(test_id) => {
            sqlx::query_as(draft_query!(""))
                .bind(test_id)
                .bind(skill.as_str())
                .bind(import_id)
                .fetch_optional(&mut *conn)
                .await?
        }
        None => None,
    };
    match draft {
        Some((version_id, revision)) => Ok(Draft {
            version_id,
            revision,
        }),
        None if matches!(state.as_str(), "preview" | "completed") => Err(SectionError::NotFound),
        None => Err(SectionError::NotReady),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    pub version_id: Uuid,
}

/// Applies the operations in order, all or nothing. `if_match` is the revision the person
/// read; it is compared after the row is locked, so two edits made from the same read cannot
/// both be applied. The revision goes up by one when something changed. On an error the
/// caller drops the transaction.
pub async fn apply_ops(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    import_id: Uuid,
    skill: Skill,
    if_match: Option<i32>,
    ops: &[Op],
) -> Result<Applied, SectionError> {
    let draft = find_draft(tx, owner, import_id, skill, true).await?;
    if if_match != Some(draft.revision) {
        return Err(SectionError::PreconditionFailed);
    }
    let mut errors = Vec::new();
    let mut changed = false;
    for (index, op) in ops.iter().enumerate() {
        if is_journaled(tx, draft.version_id, op.id).await? {
            continue;
        }
        let outcome = match &op.kind {
            OpKind::SetAnswer { question, accepted } => {
                set_answer(tx, ctx, owner, draft.version_id, op.id, *question, accepted).await?
            }
            OpKind::ClearFlag { question, flag } => {
                clear_flag(tx, ctx, draft.version_id, op.id, *question, flag).await?
            }
            OpKind::SetAudioCut | OpKind::InsertSilence => Outcome::Refused("NOT_AVAILABLE"),
        };
        match outcome {
            Outcome::Changed => changed = true,
            Outcome::Skipped => {}
            Outcome::Refused(code) => {
                let field = if code == "NOT_AVAILABLE" {
                    "op"
                } else {
                    "question"
                };
                errors.push(FieldError::new(&format!("ops[{index}].{field}"), code));
            }
        }
    }
    if !errors.is_empty() {
        return Err(SectionError::Invalid(errors));
    }
    if changed {
        bump_revision(tx, draft.version_id).await?;
    }
    Ok(Applied {
        version_id: draft.version_id,
    })
}

enum Outcome {
    Changed,
    /// Nothing to do, and nothing is journaled.
    Skipped,
    Refused(&'static str),
}

async fn bump_revision(
    tx: &mut Transaction<'_, Postgres>,
    version_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE section_versions SET revision = revision + 1 WHERE id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn is_journaled(
    tx: &mut Transaction<'_, Postgres>,
    version_id: Uuid,
    op_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM section_edit_log WHERE section_version_id = $1 AND op_id = $2)",
    )
    .bind(version_id)
    .bind(op_id)
    .fetch_one(&mut **tx)
    .await
}

struct Entry<'a> {
    version_id: Uuid,
    op_id: Uuid,
    kind: &'static str,
    target: i32,
    before: &'a Value,
    after: &'a Value,
}

async fn journal(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    entry: &Entry<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO section_edit_log (id, section_version_id, seq, op_id, kind, target, before, after, created_at) \
         VALUES ($1, $2, (SELECT COALESCE(MAX(seq), 0) + 1 FROM section_edit_log WHERE section_version_id = $2), \
                 $3, $4, $5, $6, $7, $8)",
    )
    .bind(ctx.ids.next_id())
    .bind(entry.version_id)
    .bind(entry.op_id)
    .bind(entry.kind)
    .bind(entry.target)
    .bind(entry.before)
    .bind(entry.after)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn question_id(
    tx: &mut Transaction<'_, Postgres>,
    version_id: Uuid,
    number: i32,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM questions WHERE section_version_id = $1 AND number = $2")
        .bind(version_id)
        .bind(number)
        .fetch_optional(&mut **tx)
        .await
}

/// Marks the current answer of the user superseded and returns what it held.
async fn supersede_user_answer(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    question_id: Uuid,
) -> Result<Option<(Value, Option<String>)>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE answers SET superseded_at = $2 WHERE question_id = $1 AND source = 'user' \
         AND superseded_at IS NULL RETURNING accepted, note",
    )
    .bind(question_id)
    .bind(ctx.now)
    .fetch_optional(&mut **tx)
    .await
}

async fn set_answer(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    version_id: Uuid,
    op_id: Uuid,
    number: i32,
    accepted: &[String],
) -> Result<Outcome, sqlx::Error> {
    let Some(question) = question_id(tx, version_id, number).await? else {
        return Ok(Outcome::Refused("QUESTION_NOT_FOUND"));
    };
    let grouped: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM answer_groups WHERE section_version_id = $1 AND $2 = ANY(questions))",
    )
    .bind(version_id)
    .bind(number)
    .fetch_one(&mut **tx)
    .await?;
    if grouped {
        return Ok(Outcome::Refused("ANSWER_GROUPED"));
    }
    let previous = supersede_user_answer(tx, ctx, question).await?;
    let write = AnswerWrite {
        source: Source::User,
        accepted,
        note: None,
        created_by: Some(owner),
        answer_group_id: None,
    };
    insert_answer(tx, ctx, question, &write).await?;
    let (before_accepted, before_note) = previous.unzip();
    let before = json!({"accepted": before_accepted, "note": before_note.flatten()});
    let after = json!({"accepted": accepted});
    journal(
        tx,
        ctx,
        &Entry {
            version_id,
            op_id,
            kind: "set_answer",
            target: number,
            before: &before,
            after: &after,
        },
    )
    .await?;
    Ok(Outcome::Changed)
}

async fn clear_flag(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    op_id: Uuid,
    number: i32,
    flag: &str,
) -> Result<Outcome, sqlx::Error> {
    let row: Option<(Uuid, Vec<String>)> = sqlx::query_as(
        "SELECT id, flags FROM questions WHERE section_version_id = $1 AND number = $2",
    )
    .bind(version_id)
    .bind(number)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((question, flags)) = row else {
        return Ok(Outcome::Refused("QUESTION_NOT_FOUND"));
    };
    if !flags.iter().any(|set| set == flag) {
        return Ok(Outcome::Skipped);
    }
    let remaining: Vec<String> = flags.iter().filter(|set| *set != flag).cloned().collect();
    sqlx::query("UPDATE questions SET flags = $2 WHERE id = $1")
        .bind(question)
        .bind(&remaining)
        .execute(&mut **tx)
        .await?;
    journal(
        tx,
        ctx,
        &Entry {
            version_id,
            op_id,
            kind: "clear_flag",
            target: number,
            before: &json!({"flags": flags}),
            after: &json!({"flags": remaining}),
        },
    )
    .await?;
    Ok(Outcome::Changed)
}

/// Reverses the newest edit that is not undone. The history of answers is never deleted: the
/// answer the edit wrote is marked superseded and the one it replaced is written again.
pub async fn undo(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    import_id: Uuid,
    skill: Skill,
) -> Result<Applied, SectionError> {
    let draft = find_draft(tx, owner, import_id, skill, true).await?;
    let newest: Option<(Uuid, String, i32, Value)> = sqlx::query_as(
        "SELECT id, kind, target, before FROM section_edit_log \
         WHERE section_version_id = $1 AND undone_at IS NULL ORDER BY seq DESC LIMIT 1",
    )
    .bind(draft.version_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (log_id, kind, target, before) = newest.ok_or(SectionError::NothingToUndo)?;
    if let Some(question) = question_id(tx, draft.version_id, target).await? {
        match kind.as_str() {
            "set_answer" => restore_answer(tx, ctx, owner, question, &before).await?,
            "clear_flag" => restore_flags(tx, question, &before).await?,
            _ => {}
        }
    }
    sqlx::query("UPDATE section_edit_log SET undone_at = $2 WHERE id = $1")
        .bind(log_id)
        .bind(ctx.now)
        .execute(&mut **tx)
        .await?;
    bump_revision(tx, draft.version_id).await?;
    Ok(Applied {
        version_id: draft.version_id,
    })
}

async fn restore_answer(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    question: Uuid,
    before: &Value,
) -> Result<(), sqlx::Error> {
    supersede_user_answer(tx, ctx, question).await?;
    let accepted: Option<Vec<String>> = before
        .get("accepted")
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    if let Some(accepted) = accepted {
        let note = before.get("note").and_then(Value::as_str);
        let write = AnswerWrite {
            source: Source::User,
            accepted: &accepted,
            note,
            created_by: Some(owner),
            answer_group_id: None,
        };
        insert_answer(tx, ctx, question, &write).await?;
    }
    Ok(())
}

async fn restore_flags(
    tx: &mut Transaction<'_, Postgres>,
    question: Uuid,
    before: &Value,
) -> Result<(), sqlx::Error> {
    let flags: Vec<String> = before
        .get("flags")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    sqlx::query("UPDATE questions SET flags = $2 WHERE id = $1")
        .bind(question)
        .bind(&flags)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
