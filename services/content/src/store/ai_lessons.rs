//! Listening lessons written by AI (F03-R04) as ordinary tests of the learner, and the pick of a
//! lesson by level. A lesson is `ai_made`, `unverified`, private and has no audio, so it can never
//! be an exam. Nothing here logs a sentence or an answer.

use common::taxonomy::TAXONOMY_VERSION;
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use super::labels::SKILL_LISTENING;
use super::tree::{NewTest, SaveError, create_test, lock_version, save_section_draft};
use crate::domain::answers::Source;
use crate::domain::labels::{FIELD_ACCENT, FIELD_CONTEXT, FIELD_QUESTION_TYPE, FIELD_TOPIC};
use crate::domain::lesson::Lesson;
use crate::domain::tree::{
    Answer, Evidence, Group, Question, SectionContent, Sentence, Skill, Transcript,
    TranscriptSource, WordLimit,
};

pub const SOURCE_KIND: &str = "ai_made";
const DEFAULT_TITLE_PREFIX: &str = "AI lesson level";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub version_id: Uuid,
}

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("the job belongs to another person")]
    OtherOwner,
    #[error("the lesson cannot be stored")]
    Invalid,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

impl From<SaveError> for IngestError {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::Database(error) => Self::Database(error),
            _ => Self::Invalid,
        }
    }
}

fn accepted_forms(answer: &str, more: &[String]) -> Vec<String> {
    let mut forms = vec![answer.to_owned()];
    for form in more {
        if !forms.contains(form) {
            forms.push(form.clone());
        }
    }
    forms
}

/// The tree of the lesson: the sentences as a `book` transcript with their speakers, the groups,
/// the questions with an `original` answer and the sentences that carry the answer.
pub fn content_of(lesson: &Lesson, ctx: Ctx<'_>) -> SectionContent {
    let sentences: Vec<Sentence> = lesson
        .sentences
        .iter()
        .map(|sentence| Sentence {
            text: sentence.text.clone(),
            speaker: Some(sentence.speaker.clone()),
            start_ms: None,
            end_ms: None,
            underlined: false,
            words: Vec::new(),
        })
        .collect();
    let mut content = SectionContent::default();
    content.transcripts.push(Transcript {
        part: 1,
        source: TranscriptSource::Book,
        revision: 1,
        sentences,
    });
    for (index, group) in lesson.groups.iter().enumerate() {
        let questions: Vec<Question> = group
            .questions
            .iter()
            .map(|question| {
                let text: Vec<&str> = question
                    .evidence
                    .iter()
                    .filter_map(|i| lesson.sentences.get(*i).map(|s| s.text.as_str()))
                    .collect();
                Question {
                    lineage_id: ctx.ids.next_id(),
                    number: question.number,
                    part: 1,
                    question_type: group.kind.as_str().to_owned(),
                    prompt: question.prompt.clone(),
                    body: serde_json::json!({}),
                    word_limit: group.word_limit.map(|limit| WordLimit {
                        words: limit,
                        numbers: limit,
                    }),
                    flags: Vec::new(),
                    answers: vec![Answer {
                        source: Source::Original,
                        accepted: accepted_forms(&question.answer, &question.accepted),
                        note: None,
                        created_by: None,
                        answer_group: None,
                    }],
                    evidence: Some(Evidence {
                        text: text.join(" "),
                        start_ms: None,
                        end_ms: None,
                        align_score: None,
                        page_number: None,
                        bbox: None,
                        sentence_seqs: question
                            .evidence
                            .iter()
                            .filter_map(|i| i32::try_from(*i + 1).ok())
                            .collect(),
                    }),
                }
            })
            .collect();
        let first = questions.first().map_or(1, |q| q.number);
        let last = questions.last().map_or(first, |q| q.number);
        content.groups.push(Group {
            part: 1,
            position: i32::try_from(index + 1).unwrap_or(i32::MAX),
            kind: group.kind.as_str().to_owned(),
            instruction: group.instruction.clone(),
            shared_text: None,
            options: None,
            first_question: first,
            last_question: last,
            questions,
        });
    }
    content
}

async fn existing(
    tx: &mut Transaction<'_, Postgres>,
    job_id: Uuid,
    user_id: Uuid,
) -> Result<Option<Stored>, IngestError> {
    let row: Option<(Uuid, Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT owner_id, test_id, section_id, version_id FROM ai_lessons WHERE job_id = $1",
    )
    .bind(job_id)
    .fetch_optional(&mut **tx)
    .await?;
    match row {
        None => Ok(None),
        Some((owner, ..)) if owner != user_id => Err(IngestError::OtherOwner),
        Some((_, test_id, section_id, version_id)) => Ok(Some(Stored {
            test_id,
            section_id,
            version_id,
        })),
    }
}

async fn ai_label(
    tx: &mut Transaction<'_, Postgres>,
    now: OffsetDateTime,
    test_id: Uuid,
    key: (&str, &str, i16, i16),
    value: &str,
) -> Result<(), sqlx::Error> {
    let (field, skill, part, first_question) = key;
    sqlx::query(
        "INSERT INTO test_labels (test_id, field, skill, part, first_question, source, value, \
             confidence, taxonomy_version, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'ai', $6, NULL, $7, $8)",
    )
    .bind(test_id)
    .bind(field)
    .bind(skill)
    .bind(part)
    .bind(first_question)
    .bind(value)
    .bind(i32::try_from(TAXONOMY_VERSION).unwrap_or(i32::MAX))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Stores the lesson once per compose job. Returns the ids and whether this call wrote them.
pub async fn ingest(
    pool: &PgPool,
    ctx: Ctx<'_>,
    user_id: Uuid,
    job_id: Uuid,
    lesson: &Lesson,
) -> Result<(Stored, bool), IngestError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(job_id.to_string())
        .execute(&mut *tx)
        .await?;
    if let Some(stored) = existing(&mut tx, job_id, user_id).await? {
        return Ok((stored, false));
    }
    let title = lesson
        .title
        .clone()
        .unwrap_or_else(|| format!("{DEFAULT_TITLE_PREFIX} {}", lesson.level));
    let test_id = create_test(
        &mut tx,
        ctx,
        user_id,
        &NewTest {
            title: &title,
            source_kind: SOURCE_KIND,
            test_set_id: None,
            number: None,
        },
    )
    .await?;
    let content = content_of(lesson, ctx);
    let saved = save_section_draft(
        &mut tx,
        ctx,
        user_id,
        test_id,
        Skill::Listening,
        None,
        &content,
    )
    .await?;
    lock_version(&mut tx, ctx, user_id, saved.version_id).await?;
    sqlx::query("UPDATE tests SET state = 'complete', updated_at = $2 WHERE id = $1")
        .bind(test_id)
        .bind(ctx.now)
        .execute(&mut *tx)
        .await?;
    let section_id: Uuid =
        sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1 AND skill = 'listening'")
            .bind(test_id)
            .fetch_one(&mut *tx)
            .await?;
    if let Some(topic) = lesson.topic {
        ai_label(
            &mut tx,
            ctx.now,
            test_id,
            (FIELD_TOPIC, "", 0, 0),
            topic.as_str(),
        )
        .await?;
    }
    ai_label(
        &mut tx,
        ctx.now,
        test_id,
        (FIELD_CONTEXT, SKILL_LISTENING, 1, 0),
        lesson.context.as_str(),
    )
    .await?;
    ai_label(
        &mut tx,
        ctx.now,
        test_id,
        (FIELD_ACCENT, SKILL_LISTENING, 1, 0),
        lesson.accent.as_str(),
    )
    .await?;
    for group in &content.groups {
        let first = i16::try_from(group.first_question).unwrap_or(0);
        ai_label(
            &mut tx,
            ctx.now,
            test_id,
            (FIELD_QUESTION_TYPE, SKILL_LISTENING, 0, first),
            &group.kind,
        )
        .await?;
    }
    sqlx::query(
        "INSERT INTO ai_lessons (job_id, owner_id, test_id, section_id, version_id, level, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(job_id)
    .bind(user_id)
    .bind(test_id)
    .bind(section_id)
    .bind(saved.version_id)
    .bind(lesson.level)
    .bind(ctx.now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((
        Stored {
            test_id,
            section_id,
            version_id: saved.version_id,
        },
        true,
    ))
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub title: String,
    pub level: i16,
    pub topic: Option<String>,
    pub context: Option<String>,
    pub accent: Option<String>,
    pub audio_ready: bool,
    pub created_at: OffsetDateTime,
}

type CandidateRow = (
    Uuid,
    Uuid,
    Uuid,
    String,
    i16,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
    OffsetDateTime,
);

/// The lessons of the learner at `level` that they have not finished, oldest first. A lesson of
/// somebody else, a trashed or a withdrawn one is never here.
pub async fn candidates(
    pool: &PgPool,
    user_id: Uuid,
    level: i16,
    limit: i64,
    audio_ready_only: bool,
) -> Result<Vec<Candidate>, sqlx::Error> {
    let rows: Vec<CandidateRow> = sqlx::query_as(
        "SELECT l.test_id, l.section_id, l.version_id, t.title, l.level, \
                (SELECT x.value FROM test_labels x WHERE x.test_id = l.test_id AND x.field = 'topic' \
                 ORDER BY (x.source = 'user') DESC LIMIT 1), \
                (SELECT x.value FROM test_labels x WHERE x.test_id = l.test_id AND x.field = 'context' \
                 AND x.part = 1 ORDER BY (x.source = 'user') DESC LIMIT 1), \
                (SELECT x.value FROM test_labels x WHERE x.test_id = l.test_id AND x.field = 'accent' \
                 AND x.part = 1 ORDER BY (x.source = 'user') DESC LIMIT 1), \
                NOT EXISTS (SELECT 1 FROM questions q \
                            WHERE q.section_version_id = l.version_id AND NOT EXISTS ( \
                                SELECT 1 FROM section_audio a \
                                WHERE a.section_version_id = l.version_id AND a.part = q.part)) AS audio_ready, \
                l.created_at \
         FROM ai_lessons l JOIN tests t ON t.id = l.test_id \
         WHERE l.owner_id = $1 AND t.owner_id = $1 AND l.level = $2 \
           AND t.state = 'complete' AND t.deleted_at IS NULL AND t.withdrawn_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM section_done d \
                           WHERE d.user_id = $1 AND d.section_id = l.section_id) \
           AND (NOT $4 OR NOT EXISTS (SELECT 1 FROM questions q \
                            WHERE q.section_version_id = l.version_id AND NOT EXISTS ( \
                                SELECT 1 FROM section_audio a \
                                WHERE a.section_version_id = l.version_id AND a.part = q.part))) \
         ORDER BY l.created_at, l.job_id LIMIT $3",
    )
    .bind(user_id)
    .bind(level)
    .bind(limit)
    .bind(audio_ready_only)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                test_id,
                section_id,
                version_id,
                title,
                level,
                topic,
                context,
                accent,
                audio_ready,
                created_at,
            )| {
                Candidate {
                    test_id,
                    section_id,
                    version_id,
                    title,
                    level,
                    topic,
                    context,
                    accent,
                    audio_ready,
                    created_at,
                }
            },
        )
        .collect())
}
