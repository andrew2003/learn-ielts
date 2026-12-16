//! The stored ids of the transcripts of a version.

use std::collections::{BTreeMap, BTreeSet};

use common::problem::FieldError;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::Ctx;
use super::tree::insert_sentences;
use crate::domain::hints::SOURCE_ORDER;
use crate::domain::transcript_edit::{Op, confirm, respell};
use crate::domain::tree::{Embed, TranscriptSource, Word};

/// `(part, source)` to the id of the transcript, for a version the caller was already allowed to
/// read.
pub async fn transcript_ids(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<BTreeMap<(i32, TranscriptSource), Uuid>, sqlx::Error> {
    let rows: Vec<(Uuid, i32, String)> =
        sqlx::query_as("SELECT id, part, source FROM transcripts WHERE section_version_id = $1")
            .bind(version_id)
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, part, source)| Some(((part, TranscriptSource::parse(&source)?), id)))
        .collect())
}

/// The newest version of a section of the caller's tests, draft or complete. A section of
/// somebody else's test, a deleted test and a section that does not exist are all `None`.
pub async fn newest_version(
    pool: &PgPool,
    owner: Uuid,
    section_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT v.id FROM sections s \
         JOIN tests t ON t.id = s.test_id \
         JOIN section_versions v ON v.section_id = s.id \
         WHERE s.id = $2 AND t.owner_id = $1 AND t.deleted_at IS NULL \
         ORDER BY v.number DESC LIMIT 1",
    )
    .bind(owner)
    .bind(section_id)
    .fetch_optional(pool)
    .await
}

/// One sentence of the transcript to correct, `seq` counted from 0 in its part.
#[derive(Debug, Clone, PartialEq)]
pub struct EditableSentence {
    pub seq: i32,
    pub text: String,
    pub source: TranscriptSource,
    /// `None` only on a part with an embedded video, for a sentence that has no marks.
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EditablePart {
    pub part: i32,
    pub source: TranscriptSource,
    pub embed: Option<Embed>,
    pub sentences: Vec<EditableSentence>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Editable {
    pub revision: i32,
    pub parts: Vec<EditablePart>,
}

type SentenceRow = (
    i32,
    String,
    i32,
    String,
    Option<i32>,
    Option<i32>,
    Value,
    Option<String>,
);

/// The `seq` of a stored row counts from 1; the API counts positions from 0.
fn position(seq: i32) -> i32 {
    seq.saturating_sub(1)
}

/// The revision of the corrections of a version: it changes at every correction.
pub async fn revision(conn: &mut PgConnection, version_id: Uuid) -> Result<i32, sqlx::Error> {
    let sum: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(revision), 0)::bigint FROM transcripts \
         WHERE section_version_id = $1 AND source = 'user'",
    )
    .bind(version_id)
    .fetch_one(conn)
    .await?;
    Ok(i32::try_from(sum).unwrap_or(i32::MAX))
}

/// The embedded videos of the parts that have no audio file.
pub async fn embedded_parts(
    conn: &mut PgConnection,
    version_id: Uuid,
) -> Result<BTreeMap<i32, Embed>, sqlx::Error> {
    let rows: Vec<(i32, String, String)> = sqlx::query_as(
        "SELECT e.part, e.provider, e.video_id FROM section_embeds e \
         WHERE e.section_version_id = $1 AND NOT EXISTS ( \
             SELECT 1 FROM section_audio a WHERE a.section_version_id = e.section_version_id \
               AND a.part = e.part)",
    )
    .bind(version_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(part, provider, video_id)| {
            (
                part,
                Embed {
                    part,
                    provider,
                    video_id,
                },
            )
        })
        .collect())
}

/// Per part the transcript of the first source of `SOURCE_ORDER` that has a sentence. Sentences
/// without times are left out, except on a part with an embedded video; the others keep their
/// `seq`.
pub async fn editable(conn: &mut PgConnection, version_id: Uuid) -> Result<Editable, sqlx::Error> {
    let revision = revision(&mut *conn, version_id).await?;
    let embeds = embedded_parts(&mut *conn, version_id).await?;
    let rows: Vec<SentenceRow> = sqlx::query_as(
        "SELECT t.part, t.source, s.seq, s.text, s.start_ms, s.end_ms, s.words, s.origin \
         FROM transcripts t JOIN transcript_sentences s ON s.transcript_id = t.id \
         WHERE t.section_version_id = $1 ORDER BY t.part, s.seq",
    )
    .bind(version_id)
    .fetch_all(conn)
    .await?;
    let mut by_part: BTreeMap<i32, BTreeMap<TranscriptSource, Vec<EditableSentence>>> =
        BTreeMap::new();
    for (part, source, seq, text, start_ms, end_ms, words, origin) in rows {
        let Some(source) = TranscriptSource::parse(&source) else {
            continue;
        };
        let words: Vec<Word> = serde_json::from_value(words).unwrap_or_default();
        if (start_ms.is_none() || end_ms.is_none()) && !embeds.contains_key(&part) {
            continue;
        }
        let own = origin
            .as_deref()
            .and_then(TranscriptSource::parse)
            .unwrap_or(source);
        by_part
            .entry(part)
            .or_default()
            .entry(source)
            .or_default()
            .push(EditableSentence {
                seq: position(seq),
                text,
                source: own,
                start_ms,
                end_ms,
                words,
            });
    }
    let mut parts = Vec::new();
    for (part, mut sources) in by_part {
        if let Some((source, sentences)) = SOURCE_ORDER
            .iter()
            .find_map(|source| sources.remove(source).map(|found| (*source, found)))
        {
            parts.push(EditablePart {
                part,
                source,
                embed: embeds.get(&part).cloned(),
                sentences,
            });
        }
    }
    Ok(Editable { revision, parts })
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("the transcript changed since it was read")]
    PreconditionFailed,
    #[error("an operation does not fit the transcript")]
    Invalid(Vec<FieldError>),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

fn invalid(index: usize, field: &str, code: &str) -> EditError {
    EditError::Invalid(vec![FieldError::new(
        &format!("ops[{index}].{field}"),
        code,
    )])
}

/// The `user` transcript of a part, made as a copy of the best transcript when it is not there.
async fn user_transcript(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    part: i32,
    index: usize,
) -> Result<Uuid, EditError> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transcripts WHERE section_version_id = $1 AND part = $2 AND source = 'user'",
    )
    .bind(version_id)
    .bind(part)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let mut base: Option<(Uuid, TranscriptSource)> = None;
    for source in SOURCE_ORDER
        .iter()
        .filter(|s| **s != TranscriptSource::User)
    {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT t.id FROM transcripts t WHERE t.section_version_id = $1 AND t.part = $2 \
             AND t.source = $3 AND EXISTS (SELECT 1 FROM transcript_sentences s WHERE s.transcript_id = t.id)",
        )
        .bind(version_id)
        .bind(part)
        .bind(source.as_str())
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(id) = found {
            base = Some((id, *source));
            break;
        }
    }
    let Some((base_id, base_source)) = base else {
        return Err(invalid(index, "part", "NOT_FOUND"));
    };
    let id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO transcripts (id, section_version_id, part, source, revision, created_at) \
         VALUES ($1, $2, $3, 'user', 1, $4)",
    )
    .bind(id)
    .bind(version_id)
    .bind(part)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO transcript_sentences (transcript_id, seq, text, speaker, start_ms, end_ms, \
         underlined, words, origin) \
         SELECT $1, seq, text, speaker, start_ms, end_ms, underlined, words, COALESCE(origin, $3) \
         FROM transcript_sentences WHERE transcript_id = $2",
    )
    .bind(id)
    .bind(base_id)
    .bind(base_source.as_str())
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

/// What an op does to one sentence: the new text, the words and, when the op sets or clears the
/// times, the new start and end.
type Rewritten<'a> = (
    Option<&'a str>,
    Vec<Word>,
    Option<(Option<i32>, Option<i32>)>,
);

/// Whether `part` of the version has an embedded video and no audio file.
async fn is_embedded(
    tx: &mut Transaction<'_, Postgres>,
    version_id: Uuid,
    part: i32,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM section_embeds e WHERE e.section_version_id = $1 AND e.part = $2) \
         AND NOT EXISTS (SELECT 1 FROM section_audio a WHERE a.section_version_id = $1 AND a.part = $2)",
    )
    .bind(version_id)
    .bind(part)
    .fetch_one(&mut **tx)
    .await
}

/// The `user` transcript of a part with its sentences taken away, made when it is not there.
async fn emptied_user_transcript(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    part: i32,
) -> Result<Uuid, sqlx::Error> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transcripts WHERE section_version_id = $1 AND part = $2 AND source = 'user' \
         FOR UPDATE",
    )
    .bind(version_id)
    .bind(part)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = existing {
        sqlx::query("DELETE FROM transcript_sentences WHERE transcript_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        return Ok(id);
    }
    let id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO transcripts (id, section_version_id, part, source, revision, created_at) \
         VALUES ($1, $2, $3, 'user', 1, $4)",
    )
    .bind(id)
    .bind(version_id)
    .bind(part)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

fn words_json(words: &[Word]) -> Value {
    serde_json::to_value(words).unwrap_or_else(|_| Value::Array(Vec::new()))
}

/// Applies the corrections in order, in the caller's transaction. Only `user` rows are written.
/// `if_match` is the revision the caller read.
pub async fn apply_ops(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    if_match: Option<i32>,
    ops: &[Op],
) -> Result<(), EditError> {
    sqlx::query("SELECT id FROM section_versions WHERE id = $1 FOR UPDATE")
        .bind(version_id)
        .fetch_optional(&mut **tx)
        .await?;
    if if_match != Some(revision(tx, version_id).await?) {
        return Err(EditError::PreconditionFailed);
    }
    let mut touched: BTreeSet<Uuid> = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        if op.needs_embed() && !is_embedded(tx, version_id, op.part()).await? {
            return Err(invalid(index, "part", "NOT_EMBEDDED"));
        }
        if let Op::PasteTranscript { part, sentences } = op {
            let transcript = emptied_user_transcript(tx, ctx, version_id, *part).await?;
            insert_sentences(tx, transcript, sentences).await?;
            touched.insert(transcript);
            continue;
        }
        let transcript = user_transcript(tx, ctx, version_id, op.part(), index).await?;
        let seq = match op {
            Op::EditSentence { seq, .. }
            | Op::ConfirmSentence { seq, .. }
            | Op::SetSentenceTime { seq, .. }
            | Op::ClearSentenceTime { seq, .. } => seq.saturating_add(1),
            Op::PasteTranscript { .. } => continue,
        };
        let row: Option<(String, Option<i32>, Option<i32>, Value)> = sqlx::query_as(
            "SELECT text, start_ms, end_ms, words FROM transcript_sentences \
             WHERE transcript_id = $1 AND seq = $2 FOR UPDATE",
        )
        .bind(transcript)
        .bind(seq)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((old_text, start_ms, end_ms, words)) = row else {
            return Err(invalid(index, "seq", "OUT_OF_RANGE"));
        };
        let old: Vec<Word> = serde_json::from_value(words).unwrap_or_default();
        let (text, words, marks): Rewritten<'_> = match op {
            Op::EditSentence { text, .. } => (
                Some(text.as_str()),
                respell(&old, start_ms, end_ms, text),
                None,
            ),
            Op::SetSentenceTime {
                start_ms, end_ms, ..
            } => (
                None,
                respell(&[], Some(*start_ms), Some(*end_ms), &old_text),
                Some((Some(*start_ms), Some(*end_ms))),
            ),
            Op::ClearSentenceTime { .. } => (None, Vec::new(), Some((None, None))),
            Op::ConfirmSentence { .. } | Op::PasteTranscript { .. } => (None, confirm(&old), None),
        };
        let (set_marks, new_start, new_end) = match marks {
            Some((start, end)) => (true, start, end),
            None => (false, None, None),
        };
        sqlx::query(
            "UPDATE transcript_sentences SET text = COALESCE($3, text), words = $4, origin = 'user', \
             start_ms = CASE WHEN $5 THEN $6 ELSE start_ms END, \
             end_ms = CASE WHEN $5 THEN $7 ELSE end_ms END \
             WHERE transcript_id = $1 AND seq = $2",
        )
        .bind(transcript)
        .bind(seq)
        .bind(text)
        .bind(words_json(&words))
        .bind(set_marks)
        .bind(new_start)
        .bind(new_end)
        .execute(&mut **tx)
        .await?;
        touched.insert(transcript);
    }
    let touched: Vec<Uuid> = touched.into_iter().collect();
    sqlx::query("UPDATE transcripts SET revision = revision + 1 WHERE id = ANY($1)")
        .bind(&touched)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
