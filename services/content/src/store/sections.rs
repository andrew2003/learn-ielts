//! The draft section of an import: which draft the owner is looking at, the edits made to it
//! and the undo of the newest edit. A draft is found by the owner and the import, never by its
//! id alone, and every write holds the row lock of the version.

use common::problem::FieldError;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use sqlx::PgPool;

use super::Ctx;
use super::tree::{AnswerWrite, insert_answer, load_section_version};
use crate::domain::answers::Source;
use crate::domain::hints::reading_time_hints;
use crate::domain::ops::{Op, OpKind};
use crate::domain::tree::Skill;

pub const MIN_SILENCE_MS: i32 = 1;
pub const MAX_SILENCE_MS: i32 = 600_000;
pub const MAX_SILENCES_PER_PART: i64 = 200;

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
/// One request to edit the draft of a skill.
#[derive(Debug, Clone, Copy)]
pub struct EditRequest<'a> {
    pub owner: Uuid,
    pub import_id: Uuid,
    pub skill: Skill,
    pub if_match: Option<i32>,
    pub ops: &'a [Op],
}

pub async fn apply_ops(
    tx: &mut Transaction<'_, Postgres>,
    reader: &PgPool,
    ctx: Ctx<'_>,
    request: EditRequest<'_>,
) -> Result<Applied, SectionError> {
    let EditRequest {
        owner,
        import_id,
        skill,
        if_match,
        ops,
    } = request;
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
        let version_id = draft.version_id;
        let outcome = match &op.kind {
            OpKind::SetAnswer { question, accepted } => {
                set_answer(tx, ctx, owner, version_id, op.id, *question, accepted).await?
            }
            OpKind::ClearFlag { question, flag } => {
                clear_flag(tx, ctx, version_id, op.id, *question, flag).await?
            }
            OpKind::SetAudioCut {
                part,
                start_ms,
                end_ms,
            } => set_cut(tx, ctx, version_id, op.id, *part, *start_ms, *end_ms).await?,
            OpKind::InsertSilence {
                part,
                at_ms,
                duration_ms,
            } => insert_silence(tx, ctx, version_id, op.id, *part, *at_ms, *duration_ms).await?,
            OpKind::DismissHint { part, code } => {
                if has_hint(reader, owner, version_id, *part).await? {
                    dismiss_hint(tx, ctx, version_id, op.id, *part, code).await?
                } else {
                    Outcome::Refused {
                        field: "part",
                        code: "NO_HINT",
                    }
                }
            }
        };
        match outcome {
            Outcome::Changed => changed = true,
            Outcome::Skipped => {}
            Outcome::Refused { field, code } => {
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
    Refused {
        field: &'static str,
        code: &'static str,
    },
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
        return Ok(Outcome::Refused {
            field: "question",
            code: "QUESTION_NOT_FOUND",
        });
    };
    let grouped: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM answer_groups WHERE section_version_id = $1 AND $2 = ANY(questions))",
    )
    .bind(version_id)
    .bind(number)
    .fetch_one(&mut **tx)
    .await?;
    if grouped {
        return Ok(Outcome::Refused {
            field: "question",
            code: "ANSWER_GROUPED",
        });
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
        return Ok(Outcome::Refused {
            field: "question",
            code: "QUESTION_NOT_FOUND",
        });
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

fn refused(field: &'static str, code: &'static str) -> Outcome {
    Outcome::Refused { field, code }
}

/// How long the part is on its source timeline: `None` when the part has no audio file, and
/// `Some(None)` when a file has no known length yet (marks cannot be checked then).
async fn source_length(
    tx: &mut Transaction<'_, Postgres>,
    version_id: Uuid,
    part: i32,
) -> Result<Option<Option<i64>>, sqlx::Error> {
    let (files, known, total): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(duration_ms), COALESCE(SUM(duration_ms), 0)::bigint \
         FROM section_audio WHERE section_version_id = $1 AND part = $2",
    )
    .bind(version_id)
    .bind(part)
    .fetch_one(&mut **tx)
    .await?;
    Ok(match (files, known == files) {
        (0, _) => None,
        (_, true) => Some(Some(total)),
        (_, false) => Some(None),
    })
}

async fn insert_edit(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    part: i32,
    values: &EditValues,
) -> Result<i32, sqlx::Error> {
    let seq: i32 = sqlx::query_scalar(
        "INSERT INTO audio_edits (id, section_version_id, part, seq, kind, start_ms, end_ms, at_ms, duration_ms, created_at) \
         VALUES ($1, $2, $3, (SELECT COALESCE(MAX(seq), 0) + 1 FROM audio_edits WHERE section_version_id = $2 AND part = $3), \
                 $4, $5, $6, $7, $8, $9) RETURNING seq",
    )
    .bind(ctx.ids.next_id())
    .bind(version_id)
    .bind(part)
    .bind(values.kind)
    .bind(values.start_ms)
    .bind(values.end_ms)
    .bind(values.at_ms)
    .bind(values.duration_ms)
    .bind(ctx.now)
    .fetch_one(&mut **tx)
    .await?;
    Ok(seq)
}

struct EditValues {
    kind: &'static str,
    start_ms: Option<i32>,
    end_ms: Option<i32>,
    at_ms: Option<i32>,
    duration_ms: Option<i32>,
}

async fn set_cut(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    op_id: Uuid,
    part: i32,
    start_ms: i32,
    end_ms: i32,
) -> Result<Outcome, sqlx::Error> {
    let Some(length) = source_length(tx, version_id, part).await? else {
        return Ok(refused("part", "NO_AUDIO"));
    };
    if start_ms >= end_ms {
        return Ok(refused("end_ms", "MARK_ORDER"));
    }
    if length.is_some_and(|total| i64::from(end_ms) > total) {
        return Ok(refused("end_ms", "MARK_OUT_OF_RANGE"));
    }
    let values = EditValues {
        kind: "cut",
        start_ms: Some(start_ms),
        end_ms: Some(end_ms),
        at_ms: None,
        duration_ms: None,
    };
    let seq = insert_edit(tx, ctx, version_id, part, &values).await?;
    journal(
        tx,
        ctx,
        &Entry {
            version_id,
            op_id,
            kind: "set_audio_cut",
            target: part,
            before: &json!({}),
            after: &json!({"seq": seq, "start_ms": start_ms, "end_ms": end_ms}),
        },
    )
    .await?;
    Ok(Outcome::Changed)
}

async fn insert_silence(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    op_id: Uuid,
    part: i32,
    at_ms: i32,
    duration_ms: i32,
) -> Result<Outcome, sqlx::Error> {
    let Some(length) = source_length(tx, version_id, part).await? else {
        return Ok(refused("part", "NO_AUDIO"));
    };
    if !(MIN_SILENCE_MS..=MAX_SILENCE_MS).contains(&duration_ms) {
        return Ok(refused("duration_ms", "OUT_OF_RANGE"));
    }
    if length.is_some_and(|total| i64::from(at_ms) > total) {
        return Ok(refused("at_ms", "MARK_OUT_OF_RANGE"));
    }
    let live: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audio_edits WHERE section_version_id = $1 AND part = $2 \
         AND kind = 'silence' AND undone_at IS NULL",
    )
    .bind(version_id)
    .bind(part)
    .fetch_one(&mut **tx)
    .await?;
    if live >= MAX_SILENCES_PER_PART {
        return Ok(refused("part", "TOO_MANY_EDITS"));
    }
    let values = EditValues {
        kind: "silence",
        start_ms: None,
        end_ms: None,
        at_ms: Some(at_ms),
        duration_ms: Some(duration_ms),
    };
    let seq = insert_edit(tx, ctx, version_id, part, &values).await?;
    journal(
        tx,
        ctx,
        &Entry {
            version_id,
            op_id,
            kind: "insert_silence",
            target: part,
            before: &json!({}),
            after: &json!({"seq": seq, "at_ms": at_ms, "duration_ms": duration_ms}),
        },
    )
    .await?;
    Ok(Outcome::Changed)
}

/// The parts whose reading-time suggestion the owner hid and did not take back.
pub async fn dismissed_hint_parts(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Vec<i32>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT target FROM section_edit_log WHERE section_version_id = $1 AND kind = 'dismiss' \
         AND undone_at IS NULL AND after->>'code' = 'NO_READING_TIME' ORDER BY target",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await
}

async fn has_hint(
    reader: &PgPool,
    owner: Uuid,
    version_id: Uuid,
    part: i32,
) -> Result<bool, sqlx::Error> {
    let Some(tree) = load_section_version(reader, owner, version_id).await? else {
        return Ok(false);
    };
    let dismissed = dismissed_hint_parts(reader, version_id).await?;
    Ok(
        reading_time_hints(tree.head.skill, &tree.content, &dismissed)
            .iter()
            .any(|hint| hint.part == part),
    )
}

async fn dismiss_hint(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    op_id: Uuid,
    part: i32,
    code: &str,
) -> Result<Outcome, sqlx::Error> {
    journal(
        tx,
        ctx,
        &Entry {
            version_id,
            op_id,
            kind: "dismiss",
            target: part,
            before: &json!({}),
            after: &json!({"code": code}),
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
    let newest: Option<(Uuid, String, i32, Value, Value)> = sqlx::query_as(
        "SELECT id, kind, target, before, after FROM section_edit_log \
         WHERE section_version_id = $1 AND undone_at IS NULL ORDER BY seq DESC LIMIT 1",
    )
    .bind(draft.version_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (log_id, kind, target, before, after) = newest.ok_or(SectionError::NothingToUndo)?;
    match kind.as_str() {
        "set_answer" | "clear_flag" => {
            if let Some(question) = question_id(tx, draft.version_id, target).await? {
                if kind == "set_answer" {
                    restore_answer(tx, ctx, owner, question, &before).await?;
                } else {
                    restore_flags(tx, question, &before).await?;
                }
            }
        }
        "set_audio_cut" | "insert_silence" => {
            let seq = after.get("seq").and_then(Value::as_i64).unwrap_or(0);
            sqlx::query(
                "UPDATE audio_edits SET undone_at = $4 \
                 WHERE section_version_id = $1 AND part = $2 AND seq = $3",
            )
            .bind(draft.version_id)
            .bind(target)
            .bind(seq)
            .bind(ctx.now)
            .execute(&mut **tx)
            .await?;
        }
        _ => {}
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
