//! Books, tests, sections, versions and the content tree of a section version.

use std::collections::BTreeMap;

use common::problem::FieldError;
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use crate::domain::answers::Source;
use crate::domain::tree::{
    Answer, AnswerGroup, AnswerOrder, AudioEdit, AudioFile, EditKind, Embed, Evidence, Group,
    Question, SectionContent, Sentence, Skill, Transcript, TranscriptSource, Word, WordLimit,
    question_hash, validate, variants_error,
};

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("not found")]
    NotFound,
    #[error("the version is complete and cannot be written to")]
    VersionLocked,
    #[error("the tree is not valid")]
    Invalid(Vec<FieldError>),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionState {
    Draft,
    Complete,
}

impl VersionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Complete => "complete",
        }
    }

    fn parse(text: &str) -> Self {
        if text == "complete" {
            Self::Complete
        } else {
            Self::Draft
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateFilter {
    Any,
    Draft,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSection {
    pub version_id: Uuid,
    pub number: i32,
    pub revision: i32,
    pub question_count: usize,
    pub missing_numbers: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VersionHead {
    pub version_id: Uuid,
    pub section_id: Uuid,
    pub test_id: Uuid,
    pub skill: Skill,
    pub number: i32,
    pub state: VersionState,
    pub revision: i32,
    pub import_id: Option<Uuid>,
    pub locked_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SectionTree {
    pub head: VersionHead,
    pub content: SectionContent,
    pub question_count: usize,
    pub missing_numbers: Vec<i32>,
    /// `question_hash` of every question, by number.
    pub question_hashes: BTreeMap<i32, Vec<u8>>,
    /// Stored ids of `content.groups`, in the same order.
    pub group_ids: Vec<Uuid>,
    /// Stored ids of `content.answer_groups`, in the same order.
    pub answer_group_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnswerRecord {
    pub source: Source,
    pub accepted: Vec<String>,
    pub note: Option<String>,
    pub created_by: Option<Uuid>,
    pub created_at: OffsetDateTime,
    pub superseded_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct NewTest<'a> {
    pub title: &'a str,
    pub source_kind: &'a str,
    pub test_set_id: Option<Uuid>,
    pub number: Option<i32>,
}

pub async fn create_test_set(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    title: &str,
    source_kind: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO test_sets (id, owner_id, title, source_kind, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $5)",
    )
    .bind(id)
    .bind(owner_id)
    .bind(title)
    .bind(source_kind)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

/// A test of this owner. A book of another owner, or a number already used in the book, is
/// refused by the database.
pub async fn create_test(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    test: &NewTest<'_>,
) -> Result<Uuid, sqlx::Error> {
    let id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO tests (id, owner_id, test_set_id, number, title, source_kind, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
    )
    .bind(id)
    .bind(owner_id)
    .bind(test.test_set_id)
    .bind(test.number)
    .bind(test.title)
    .bind(test.source_kind)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

/// The section of `skill` in the owner's test, made when it is not there yet and locked for the
/// rest of the transaction. `None` when the test is not the owner's.
pub async fn ensure_section(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    test_id: Uuid,
    skill: Skill,
) -> Result<Option<Uuid>, sqlx::Error> {
    let owned: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM tests WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL",
    )
    .bind(test_id)
    .bind(owner_id)
    .fetch_optional(&mut **tx)
    .await?;
    if owned.is_none() {
        return Ok(None);
    }
    sqlx::query(
        "INSERT INTO sections (id, test_id, skill, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (test_id, skill) DO NOTHING",
    )
    .bind(ctx.ids.next_id())
    .bind(test_id)
    .bind(skill.as_str())
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1 AND skill = $2 FOR UPDATE")
        .bind(test_id)
        .bind(skill.as_str())
        .fetch_optional(&mut **tx)
        .await
}

/// Saves `content` as the draft of the section. A draft is replaced and its revision goes up by
/// one; when the newest version is complete (or there is none) a new draft with the next
/// number is made. A complete version is never written to.
pub async fn save_section_draft(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    test_id: Uuid,
    skill: Skill,
    import_id: Option<Uuid>,
    content: &SectionContent,
) -> Result<SavedSection, SaveError> {
    let errors = validate(skill, content);
    if !errors.is_empty() {
        return Err(SaveError::Invalid(errors));
    }
    let section_id = ensure_section(tx, ctx, owner_id, test_id, skill)
        .await?
        .ok_or(SaveError::NotFound)?;
    let newest: Option<(Uuid, i32, String, i32)> = sqlx::query_as(
        "SELECT id, number, state, revision FROM section_versions \
         WHERE section_id = $1 ORDER BY number DESC LIMIT 1",
    )
    .bind(section_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (version_id, number, revision) = match newest {
        Some((id, number, state, revision)) if state == "draft" => {
            clear_content(tx, id).await?;
            sqlx::query(
                "UPDATE section_versions SET revision = revision + 1, \
                 import_id = COALESCE($2, import_id) WHERE id = $1",
            )
            .bind(id)
            .bind(import_id)
            .execute(&mut **tx)
            .await?;
            (id, number, revision + 1)
        }
        other => {
            let number = other.map_or(1, |(_, number, _, _)| number + 1);
            let id = ctx.ids.next_id();
            sqlx::query(
                "INSERT INTO section_versions (id, section_id, number, state, revision, import_id, created_at) \
                 VALUES ($1, $2, $3, 'draft', 1, $4, $5)",
            )
            .bind(id)
            .bind(section_id)
            .bind(number)
            .bind(import_id)
            .bind(ctx.now)
            .execute(&mut **tx)
            .await?;
            (id, number, 1)
        }
    };
    write_content(tx, ctx, version_id, content).await?;
    Ok(SavedSection {
        version_id,
        number,
        revision,
        question_count: content.question_count(),
        missing_numbers: content.missing_numbers(skill),
    })
}

/// Replaces the content of one named version. A complete version answers `VersionLocked`.
pub async fn replace_version_content(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    version_id: Uuid,
    content: &SectionContent,
) -> Result<SavedSection, SaveError> {
    let head = locked_head(tx, owner_id, version_id).await?;
    if head.state == VersionState::Complete {
        return Err(SaveError::VersionLocked);
    }
    let errors = validate(head.skill, content);
    if !errors.is_empty() {
        return Err(SaveError::Invalid(errors));
    }
    clear_content(tx, version_id).await?;
    sqlx::query("UPDATE section_versions SET revision = revision + 1 WHERE id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await?;
    write_content(tx, ctx, version_id, content).await?;
    Ok(SavedSection {
        version_id,
        number: head.number,
        revision: head.revision + 1,
        question_count: content.question_count(),
        missing_numbers: content.missing_numbers(head.skill),
    })
}

/// Marks a draft complete. Locking a complete version again does nothing and answers `false`.
pub async fn lock_version(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    version_id: Uuid,
) -> Result<bool, SaveError> {
    let head = locked_head(tx, owner_id, version_id).await?;
    if head.state == VersionState::Complete {
        return Ok(false);
    }
    sqlx::query("UPDATE section_versions SET state = 'complete', locked_at = $2 WHERE id = $1")
        .bind(version_id)
        .bind(ctx.now)
        .execute(&mut **tx)
        .await?;
    Ok(true)
}

/// One edit of the current answer of a source.
#[derive(Debug, Clone, Copy)]
pub struct AnswerEdit<'a> {
    pub number: i32,
    pub source: Source,
    pub accepted: &'a [String],
    pub note: Option<&'a str>,
    pub created_by: Option<Uuid>,
}

/// Appends a new current answer of `edit.source` to a draft question; the old one stays in the
/// history, marked as replaced.
pub async fn set_answer(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner_id: Uuid,
    version_id: Uuid,
    edit: &AnswerEdit<'_>,
) -> Result<(), SaveError> {
    let head = locked_head(tx, owner_id, version_id).await?;
    if head.state == VersionState::Complete {
        return Err(SaveError::VersionLocked);
    }
    if let Some(code) = variants_error(edit.accepted) {
        return Err(SaveError::Invalid(vec![FieldError::new("accepted", code)]));
    }
    let question_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM questions WHERE section_version_id = $1 AND number = $2",
    )
    .bind(version_id)
    .bind(edit.number)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(SaveError::NotFound)?;
    let group: Option<Uuid> = sqlx::query_scalar(
        "UPDATE answers SET superseded_at = $3 WHERE question_id = $1 AND source = $2 \
         AND superseded_at IS NULL RETURNING answer_group_id",
    )
    .bind(question_id)
    .bind(edit.source.as_str())
    .bind(ctx.now)
    .fetch_optional(&mut **tx)
    .await?
    .flatten();
    let write = AnswerWrite {
        source: edit.source,
        accepted: edit.accepted,
        note: edit.note,
        created_by: edit.created_by,
        answer_group_id: group,
    };
    insert_answer(tx, ctx, question_id, &write).await?;
    sqlx::query("UPDATE section_versions SET revision = revision + 1 WHERE id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Every answer ever stored for a question of the owner's version, oldest first.
pub async fn answer_history(
    pool: &PgPool,
    owner_id: Uuid,
    version_id: Uuid,
    number: i32,
) -> Result<Vec<AnswerRecord>, sqlx::Error> {
    #[derive(FromRow)]
    struct Row {
        source: String,
        accepted: Value,
        note: Option<String>,
        created_by: Option<Uuid>,
        created_at: OffsetDateTime,
        superseded_at: Option<OffsetDateTime>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.source, a.accepted, a.note, a.created_by, a.created_at, a.superseded_at \
         FROM answers a \
         JOIN questions q ON q.id = a.question_id \
         JOIN section_versions v ON v.id = q.section_version_id \
         JOIN sections s ON s.id = v.section_id \
         JOIN tests t ON t.id = s.test_id \
         WHERE q.section_version_id = $1 AND q.number = $2 \
           AND t.owner_id = $3 AND t.deleted_at IS NULL \
         ORDER BY a.created_at, a.id",
    )
    .bind(version_id)
    .bind(number)
    .bind(owner_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(AnswerRecord {
                source: Source::parse(&row.source)?,
                accepted: serde_json::from_value(row.accepted).ok()?,
                note: row.note,
                created_by: row.created_by,
                created_at: row.created_at,
                superseded_at: row.superseded_at,
            })
        })
        .collect())
}

#[derive(FromRow)]
struct HeadRow {
    id: Uuid,
    section_id: Uuid,
    test_id: Uuid,
    skill: String,
    number: i32,
    state: String,
    revision: i32,
    import_id: Option<Uuid>,
    locked_at: Option<OffsetDateTime>,
}

impl HeadRow {
    fn into_head(self) -> Option<VersionHead> {
        Some(VersionHead {
            version_id: self.id,
            section_id: self.section_id,
            test_id: self.test_id,
            skill: Skill::parse(&self.skill)?,
            number: self.number,
            state: VersionState::parse(&self.state),
            revision: self.revision,
            import_id: self.import_id,
            locked_at: self.locked_at,
        })
    }
}

macro_rules! head_query {
    ($tail:literal) => {
        concat!(
            "SELECT v.id, v.section_id, s.test_id, s.skill, v.number, v.state, v.revision, \
             v.import_id, v.locked_at FROM section_versions v \
             JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id ",
            $tail
        )
    };
}

pub(super) async fn locked_head(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    version_id: Uuid,
) -> Result<VersionHead, SaveError> {
    let row: Option<HeadRow> = sqlx::query_as(head_query!(
        "WHERE v.id = $1 AND t.owner_id = $2 AND t.deleted_at IS NULL FOR UPDATE OF v"
    ))
    .bind(version_id)
    .bind(owner_id)
    .fetch_optional(&mut **tx)
    .await?;
    row.and_then(HeadRow::into_head).ok_or(SaveError::NotFound)
}

async fn clear_content(
    tx: &mut Transaction<'_, Postgres>,
    version_id: Uuid,
) -> Result<(), sqlx::Error> {
    for sql in [
        "DELETE FROM section_audio WHERE section_version_id = $1",
        "DELETE FROM section_embeds WHERE section_version_id = $1",
        "DELETE FROM audio_edits WHERE section_version_id = $1",
        "DELETE FROM transcripts WHERE section_version_id = $1",
        "DELETE FROM question_groups WHERE section_version_id = $1",
        "DELETE FROM answer_groups WHERE section_version_id = $1",
        "DELETE FROM section_edit_log WHERE section_version_id = $1",
    ] {
        sqlx::query(sql).bind(version_id).execute(&mut **tx).await?;
    }
    Ok(())
}

pub(crate) struct AnswerWrite<'a> {
    pub source: Source,
    pub accepted: &'a [String],
    pub note: Option<&'a str>,
    pub created_by: Option<Uuid>,
    pub answer_group_id: Option<Uuid>,
}

pub(crate) async fn insert_answer(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    question_id: Uuid,
    answer: &AnswerWrite<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO answers (id, question_id, source, accepted, note, answer_group_id, created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(ctx.ids.next_id())
    .bind(question_id)
    .bind(answer.source.as_str())
    .bind(serde_json::json!(answer.accepted))
    .bind(answer.note)
    .bind(answer.answer_group_id)
    .bind(answer.created_by)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn write_content(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    content: &SectionContent,
) -> Result<(), sqlx::Error> {
    for file in &content.audio {
        sqlx::query(
            "INSERT INTO section_audio (section_version_id, part, position, file_id, duration_ms) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(version_id)
        .bind(file.part)
        .bind(file.position)
        .bind(file.file_id)
        .bind(file.duration_ms)
        .execute(&mut **tx)
        .await?;
    }
    for embed in &content.embeds {
        sqlx::query(
            "INSERT INTO section_embeds (section_version_id, part, provider, video_id) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(version_id)
        .bind(embed.part)
        .bind(&embed.provider)
        .bind(&embed.video_id)
        .execute(&mut **tx)
        .await?;
    }
    for edit in &content.audio_edits {
        sqlx::query(
            "INSERT INTO audio_edits (id, section_version_id, part, seq, kind, start_ms, end_ms, \
             at_ms, duration_ms, undone_at, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(ctx.ids.next_id())
        .bind(version_id)
        .bind(edit.part)
        .bind(edit.seq)
        .bind(edit.kind.as_str())
        .bind(edit.start_ms)
        .bind(edit.end_ms)
        .bind(edit.at_ms)
        .bind(edit.duration_ms)
        .bind(edit.undone.then_some(ctx.now))
        .bind(ctx.now)
        .execute(&mut **tx)
        .await?;
    }
    let mut answer_group_ids = Vec::with_capacity(content.answer_groups.len());
    for group in &content.answer_groups {
        let id = ctx.ids.next_id();
        sqlx::query(
            "INSERT INTO answer_groups (id, section_version_id, questions, accepted_set, ordering, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(version_id)
        .bind(&group.questions)
        .bind(serde_json::json!(group.accepted_set))
        .bind(group.order.as_str())
        .bind(ctx.now)
        .execute(&mut **tx)
        .await?;
        answer_group_ids.push(id);
    }
    for group in &content.groups {
        let group_id = ctx.ids.next_id();
        sqlx::query(
            "INSERT INTO question_groups (id, section_version_id, part, position, kind, instruction, \
             shared_text, options, first_question, last_question) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(group_id)
        .bind(version_id)
        .bind(group.part)
        .bind(group.position)
        .bind(&group.kind)
        .bind(&group.instruction)
        .bind(&group.shared_text)
        .bind(&group.options)
        .bind(group.first_question)
        .bind(group.last_question)
        .execute(&mut **tx)
        .await?;
        for question in &group.questions {
            write_question(tx, ctx, version_id, group_id, question, &answer_group_ids).await?;
        }
    }
    for transcript in &content.transcripts {
        write_transcript(tx, ctx, version_id, transcript).await?;
    }
    Ok(())
}

async fn write_question(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    group_id: Uuid,
    question: &Question,
    answer_group_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    let question_id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO questions (id, lineage_id, section_version_id, group_id, number, part, \
         question_type, prompt, body, word_limit_words, word_limit_numbers, flags, question_hash, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(question_id)
    .bind(question.lineage_id)
    .bind(version_id)
    .bind(group_id)
    .bind(question.number)
    .bind(question.part)
    .bind(&question.question_type)
    .bind(&question.prompt)
    .bind(&question.body)
    .bind(question.word_limit.map(|limit| limit.words))
    .bind(question.word_limit.map(|limit| limit.numbers))
    .bind(&question.flags)
    .bind(question_hash(question))
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    for answer in &question.answers {
        let group = answer
            .answer_group
            .and_then(|index| answer_group_ids.get(index).copied());
        let write = AnswerWrite {
            source: answer.source,
            accepted: &answer.accepted,
            note: answer.note.as_deref(),
            created_by: answer.created_by,
            answer_group_id: group,
        };
        insert_answer(tx, ctx, question_id, &write).await?;
    }
    if let Some(evidence) = &question.evidence {
        sqlx::query(
            "INSERT INTO question_evidence (question_id, text, start_ms, end_ms, align_score, \
             page_number, bbox, sentence_seqs) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(question_id)
        .bind(&evidence.text)
        .bind(evidence.start_ms)
        .bind(evidence.end_ms)
        .bind(evidence.align_score)
        .bind(evidence.page_number)
        .bind(evidence.bbox.map(|bbox| serde_json::json!(bbox)))
        .bind(&evidence.sentence_seqs)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(crate) async fn write_transcript(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    transcript: &Transcript,
) -> Result<(), sqlx::Error> {
    let transcript_id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO transcripts (id, section_version_id, part, source, revision, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(transcript_id)
    .bind(version_id)
    .bind(transcript.part)
    .bind(transcript.source.as_str())
    .bind(transcript.revision)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    insert_sentences(tx, transcript_id, &transcript.sentences).await
}

/// Writes `sentences` as the sentences of the transcript, numbered from 1.
pub(crate) async fn insert_sentences(
    tx: &mut Transaction<'_, Postgres>,
    transcript_id: Uuid,
    sentences: &[Sentence],
) -> Result<(), sqlx::Error> {
    if sentences.is_empty() {
        return Ok(());
    }
    let seqs: Vec<i32> = (1..).take(sentences.len()).collect();
    let texts: Vec<&str> = sentences.iter().map(|s| s.text.as_str()).collect();
    let speakers: Vec<Option<&str>> = sentences.iter().map(|s| s.speaker.as_deref()).collect();
    let starts: Vec<Option<i32>> = sentences.iter().map(|s| s.start_ms).collect();
    let ends: Vec<Option<i32>> = sentences.iter().map(|s| s.end_ms).collect();
    let underlined: Vec<bool> = sentences.iter().map(|s| s.underlined).collect();
    let words: Vec<Value> = sentences
        .iter()
        .map(|s| serde_json::to_value(&s.words).unwrap_or_else(|_| Value::Array(Vec::new())))
        .collect();
    sqlx::query(
        "INSERT INTO transcript_sentences (transcript_id, seq, text, speaker, start_ms, end_ms, underlined, words) \
         SELECT $1, seq, text, speaker, start_ms, end_ms, underlined, words \
         FROM UNNEST($2::int[], $3::text[], $4::text[], $5::int[], $6::int[], $7::bool[], $8::jsonb[]) \
              AS t(seq, text, speaker, start_ms, end_ms, underlined, words)",
    )
    .bind(transcript_id)
    .bind(&seqs)
    .bind(&texts)
    .bind(&speakers)
    .bind(&starts)
    .bind(&ends)
    .bind(&underlined)
    .bind(&words)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The version `version_id`, when it belongs to the owner's tests. Ten queries, one per table,
/// whatever the number of questions.
pub async fn load_section_version(
    pool: &PgPool,
    owner_id: Uuid,
    version_id: Uuid,
) -> Result<Option<SectionTree>, sqlx::Error> {
    let row: Option<HeadRow> = sqlx::query_as(head_query!(
        "WHERE v.id = $1 AND t.owner_id = $2 AND t.deleted_at IS NULL"
    ))
    .bind(version_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await?;
    match row.and_then(HeadRow::into_head) {
        Some(head) => Ok(Some(load_tree(pool, head).await?)),
        None => Ok(None),
    }
}

/// The newest version of a skill in the owner's test, optionally only a draft or only a complete one.
pub async fn load_latest_section(
    pool: &PgPool,
    owner_id: Uuid,
    test_id: Uuid,
    skill: Skill,
    filter: StateFilter,
) -> Result<Option<SectionTree>, sqlx::Error> {
    let state = match filter {
        StateFilter::Any => None,
        StateFilter::Draft => Some("draft"),
        StateFilter::Complete => Some("complete"),
    };
    let row: Option<HeadRow> = sqlx::query_as(head_query!(
        "WHERE t.id = $1 AND s.skill = $2 AND t.owner_id = $3 AND t.deleted_at IS NULL \
         AND ($4::text IS NULL OR v.state = $4) ORDER BY v.number DESC LIMIT 1"
    ))
    .bind(test_id)
    .bind(skill.as_str())
    .bind(owner_id)
    .bind(state)
    .fetch_optional(pool)
    .await?;
    match row.and_then(HeadRow::into_head) {
        Some(head) => Ok(Some(load_tree(pool, head).await?)),
        None => Ok(None),
    }
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, sqlx::Error> {
    serde_json::from_value(value).map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

fn corrupt(what: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("unknown {what} value in the database").into())
}

async fn load_tree(pool: &PgPool, head: VersionHead) -> Result<SectionTree, sqlx::Error> {
    let version_id = head.version_id;
    let audio = load_audio(pool, version_id).await?;
    let embeds = load_embeds(pool, version_id).await?;
    let audio_edits = load_edits(pool, version_id).await?;
    let transcripts = load_transcripts(pool, version_id).await?;
    let answer_group_rows = load_answer_groups(pool, version_id).await?;
    let (groups, question_hashes, group_ids) =
        load_groups(pool, version_id, &answer_group_rows).await?;
    let answer_group_ids = answer_group_rows.iter().map(|row| row.id).collect();
    let answer_groups = answer_group_rows.into_iter().map(|row| row.group).collect();
    let content = SectionContent {
        audio,
        groups,
        answer_groups,
        transcripts,
        audio_edits,
        embeds,
    };
    Ok(SectionTree {
        question_count: content.question_count(),
        missing_numbers: content.missing_numbers(head.skill),
        head,
        content,
        question_hashes,
        group_ids,
        answer_group_ids,
    })
}

pub(crate) async fn load_audio(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Vec<AudioFile>, sqlx::Error> {
    let rows: Vec<(i32, i32, Uuid, Option<i32>)> = sqlx::query_as(
        "SELECT part, position, file_id, duration_ms FROM section_audio \
         WHERE section_version_id = $1 ORDER BY part, position",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(part, position, file_id, duration_ms)| AudioFile {
            part,
            position,
            file_id,
            duration_ms,
        })
        .collect())
}

pub(crate) async fn load_embeds(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Vec<Embed>, sqlx::Error> {
    let rows: Vec<(i32, String, String)> = sqlx::query_as(
        "SELECT part, provider, video_id FROM section_embeds \
         WHERE section_version_id = $1 ORDER BY part",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(part, provider, video_id)| Embed {
            part,
            provider,
            video_id,
        })
        .collect())
}

pub(crate) async fn load_edits(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Vec<AudioEdit>, sqlx::Error> {
    #[derive(FromRow)]
    struct Row {
        part: i32,
        seq: i32,
        kind: String,
        start_ms: Option<i32>,
        end_ms: Option<i32>,
        at_ms: Option<i32>,
        duration_ms: Option<i32>,
        undone_at: Option<OffsetDateTime>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT part, seq, kind, start_ms, end_ms, at_ms, duration_ms, undone_at FROM audio_edits \
         WHERE section_version_id = $1 ORDER BY part, seq",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AudioEdit {
                part: row.part,
                seq: row.seq,
                kind: EditKind::parse(&row.kind).ok_or_else(|| corrupt("edit kind"))?,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                at_ms: row.at_ms,
                duration_ms: row.duration_ms,
                undone: row.undone_at.is_some(),
            })
        })
        .collect()
}

async fn load_transcripts(pool: &PgPool, version_id: Uuid) -> Result<Vec<Transcript>, sqlx::Error> {
    let heads: Vec<(Uuid, i32, String, i32)> = sqlx::query_as(
        "SELECT id, part, source, revision FROM transcripts \
         WHERE section_version_id = $1 ORDER BY part, source",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    #[derive(FromRow)]
    struct Row {
        transcript_id: Uuid,
        text: String,
        speaker: Option<String>,
        start_ms: Option<i32>,
        end_ms: Option<i32>,
        underlined: bool,
        words: Value,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.transcript_id, s.text, s.speaker, s.start_ms, s.end_ms, s.underlined, s.words \
         FROM transcript_sentences s JOIN transcripts t ON t.id = s.transcript_id \
         WHERE t.section_version_id = $1 ORDER BY s.transcript_id, s.seq",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let mut sentences: BTreeMap<Uuid, Vec<Sentence>> = BTreeMap::new();
    for row in rows {
        let words: Vec<Word> = decode(row.words)?;
        sentences
            .entry(row.transcript_id)
            .or_default()
            .push(Sentence {
                text: row.text,
                speaker: row.speaker,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                underlined: row.underlined,
                words,
            });
    }
    heads
        .into_iter()
        .map(|(id, part, source, revision)| {
            Ok(Transcript {
                part,
                source: TranscriptSource::parse(&source)
                    .ok_or_else(|| corrupt("transcript source"))?,
                revision,
                sentences: sentences.remove(&id).unwrap_or_default(),
            })
        })
        .collect()
}

struct AnswerGroupRow {
    id: Uuid,
    group: AnswerGroup,
}

async fn load_answer_groups(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Vec<AnswerGroupRow>, sqlx::Error> {
    let rows: Vec<(Uuid, Vec<i32>, Value, String)> = sqlx::query_as(
        "SELECT id, questions, accepted_set, ordering FROM answer_groups \
         WHERE section_version_id = $1 ORDER BY questions, id",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(id, questions, accepted_set, ordering)| {
            Ok(AnswerGroupRow {
                id,
                group: AnswerGroup {
                    questions,
                    accepted_set: decode(accepted_set)?,
                    order: AnswerOrder::parse(&ordering).ok_or_else(|| corrupt("answer order"))?,
                },
            })
        })
        .collect()
}

#[derive(FromRow)]
struct GroupRow {
    id: Uuid,
    part: i32,
    position: i32,
    kind: String,
    instruction: String,
    shared_text: Option<String>,
    options: Option<Value>,
    first_question: i32,
    last_question: i32,
}

#[derive(FromRow)]
struct QuestionRow {
    id: Uuid,
    lineage_id: Uuid,
    group_id: Uuid,
    number: i32,
    part: i32,
    question_type: String,
    prompt: String,
    body: Value,
    word_limit_words: Option<i32>,
    word_limit_numbers: Option<i32>,
    flags: Vec<String>,
    question_hash: Vec<u8>,
}

#[derive(FromRow)]
struct AnswerRow {
    question_id: Uuid,
    source: String,
    accepted: Value,
    note: Option<String>,
    answer_group_id: Option<Uuid>,
    created_by: Option<Uuid>,
}

#[derive(FromRow)]
struct EvidenceRow {
    question_id: Uuid,
    text: String,
    start_ms: Option<i32>,
    end_ms: Option<i32>,
    align_score: Option<f32>,
    page_number: Option<i32>,
    bbox: Option<Value>,
    sentence_seqs: Vec<i32>,
}

async fn load_groups(
    pool: &PgPool,
    version_id: Uuid,
    answer_groups: &[AnswerGroupRow],
) -> Result<(Vec<Group>, BTreeMap<i32, Vec<u8>>, Vec<Uuid>), sqlx::Error> {
    let group_rows: Vec<GroupRow> = sqlx::query_as(
        "SELECT id, part, position, kind, instruction, shared_text, options, first_question, last_question \
         FROM question_groups WHERE section_version_id = $1 ORDER BY part, position",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let question_rows: Vec<QuestionRow> = sqlx::query_as(
        "SELECT id, lineage_id, group_id, number, part, question_type, prompt, body, \
         word_limit_words, word_limit_numbers, flags, question_hash \
         FROM questions WHERE section_version_id = $1 ORDER BY number",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let answer_rows: Vec<AnswerRow> = sqlx::query_as(
        "SELECT a.question_id, a.source, a.accepted, a.note, a.answer_group_id, a.created_by \
         FROM answers a JOIN questions q ON q.id = a.question_id \
         WHERE q.section_version_id = $1 AND a.superseded_at IS NULL ORDER BY a.created_at, a.id",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let evidence_rows: Vec<EvidenceRow> = sqlx::query_as(
        "SELECT e.question_id, e.text, e.start_ms, e.end_ms, e.align_score, e.page_number, e.bbox, e.sentence_seqs \
         FROM question_evidence e JOIN questions q ON q.id = e.question_id \
         WHERE q.section_version_id = $1",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;

    let mut answers: BTreeMap<Uuid, Vec<Answer>> = BTreeMap::new();
    for row in answer_rows {
        let answer_group = row
            .answer_group_id
            .and_then(|id| answer_groups.iter().position(|group| group.id == id));
        answers.entry(row.question_id).or_default().push(Answer {
            source: Source::parse(&row.source).ok_or_else(|| corrupt("answer source"))?,
            accepted: decode(row.accepted)?,
            note: row.note,
            created_by: row.created_by,
            answer_group,
        });
    }
    for list in answers.values_mut() {
        list.sort_by_key(|answer| answer.source);
    }
    let mut evidence: BTreeMap<Uuid, Evidence> = BTreeMap::new();
    for row in evidence_rows {
        let bbox = match row.bbox {
            Some(value) => Some(decode::<[f64; 4]>(value)?),
            None => None,
        };
        evidence.insert(
            row.question_id,
            Evidence {
                text: row.text,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                align_score: row.align_score,
                page_number: row.page_number,
                bbox,
                sentence_seqs: row.sentence_seqs,
            },
        );
    }
    let mut hashes = BTreeMap::new();
    let mut by_group: BTreeMap<Uuid, Vec<Question>> = BTreeMap::new();
    for row in question_rows {
        hashes.insert(row.number, row.question_hash);
        let word_limit = match (row.word_limit_words, row.word_limit_numbers) {
            (Some(words), Some(numbers)) => Some(WordLimit { words, numbers }),
            _ => None,
        };
        by_group.entry(row.group_id).or_default().push(Question {
            lineage_id: row.lineage_id,
            number: row.number,
            part: row.part,
            question_type: row.question_type,
            prompt: row.prompt,
            body: row.body,
            word_limit,
            flags: row.flags,
            answers: answers.remove(&row.id).unwrap_or_default(),
            evidence: evidence.remove(&row.id),
        });
    }
    let group_ids = group_rows.iter().map(|row| row.id).collect();
    let groups = group_rows
        .into_iter()
        .map(|row| Group {
            part: row.part,
            position: row.position,
            kind: row.kind,
            instruction: row.instruction,
            shared_text: row.shared_text,
            options: row.options,
            first_question: row.first_question,
            last_question: row.last_question,
            questions: by_group.remove(&row.id).unwrap_or_default(),
        })
        .collect();
    Ok((groups, hashes, group_ids))
}
