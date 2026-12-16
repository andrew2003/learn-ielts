//! Classification of a finished Listening test (F01-R10): the job rows, what the classifier of
//! ai-media may read, and the labels it may write. Only `ai` label rows are ever written here;
//! the rows of a person are neither read for writing nor changed. The material holds transcript
//! text: it is never logged.

use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use super::labels::SKILL_LISTENING;
use super::suggest::best_sentences;
use crate::domain::classify::{
    MAX_GROUPS, MAX_PARTS, MAX_SAMPLES, MAX_SENTENCES_PER_PART, SKILL, cut,
};
use crate::domain::labels::{
    ClassifyPlan, FIELD_ACCENT, FIELD_CONTEXT, FIELD_QUESTION_TYPE, FIELD_TOPIC,
};
use common::taxonomy::TAXONOMY_VERSION;

/// Rows for the Listening versions that were just locked, in the transaction of `complete`. A
/// version that has a row already gets no second one.
pub async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    test_id: Uuid,
    version_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO classify_jobs (id, test_id, version_id, owner_id, state, created_at) \
         VALUES ($1, $2, $3, $4, 'new', $5) ON CONFLICT (version_id) DO NOTHING",
    )
    .bind(ctx.ids.next_id())
    .bind(test_id)
    .bind(version_id)
    .bind(owner)
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, FromRow)]
pub struct OpenJob {
    pub id: Uuid,
    pub test_id: Uuid,
    pub version_id: Uuid,
    pub owner_id: Uuid,
    pub job_id: Option<Uuid>,
    pub state: String,
    pub asked_at: Option<OffsetDateTime>,
}

/// Rows that still wait for a move, oldest first.
pub async fn open_jobs(pool: &PgPool, limit: i64) -> Result<Vec<OpenJob>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, test_id, version_id, owner_id, job_id, state, asked_at FROM classify_jobs \
         WHERE applied_at IS NULL AND state IN ('new', 'waiting') \
         ORDER BY created_at, id LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn mark_waiting(
    pool: &PgPool,
    row: Uuid,
    job_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE classify_jobs SET state = 'waiting', job_id = $2, asked_at = $3 \
         WHERE id = $1 AND state = 'new' AND applied_at IS NULL",
    )
    .bind(row)
    .bind(job_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Ends the row as failed. Nothing is guessed: the test shows `needs_check`.
pub async fn fail(
    pool: &PgPool,
    row: Uuid,
    code: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE classify_jobs SET state = 'failed', code = $2, finished_at = $3, applied_at = $3 \
         WHERE id = $1 AND applied_at IS NULL",
    )
    .bind(row)
    .bind(code)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// The part numbers and group positions of a version, to tell which entries of a result exist.
pub async fn shape(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<(Vec<i32>, Vec<(i32, i32)>), sqlx::Error> {
    let groups: Vec<(i32, i32, i32)> = sqlx::query_as(
        "SELECT position, first_question, part FROM question_groups \
         WHERE section_version_id = $1 ORDER BY position",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let mut parts: Vec<i32> = groups.iter().map(|(_, _, part)| *part).collect();
    let transcript_parts: Vec<i32> =
        sqlx::query_scalar("SELECT DISTINCT part FROM transcripts WHERE section_version_id = $1")
            .bind(version_id)
            .fetch_all(pool)
            .await?;
    parts.extend(transcript_parts);
    parts.sort_unstable();
    parts.dedup();
    Ok((parts, groups.into_iter().map(|(p, f, _)| (p, f)).collect()))
}

/// Writes the `ai` labels of a result and ends the row, once: the first caller claims the row,
/// a repeat finds it claimed and writes nothing. Returns whether this call wrote.
pub async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    row: &OpenJob,
    plan: &ClassifyPlan,
    first_questions: &[(i32, i32)],
    needs_check: &[String],
) -> Result<bool, sqlx::Error> {
    let claimed = sqlx::query(
        "UPDATE classify_jobs SET applied_at = $2, finished_at = $2, state = 'done', \
             needs_check = $3 \
         WHERE id = $1 AND applied_at IS NULL",
    )
    .bind(row.id)
    .bind(ctx.now)
    .bind(needs_check)
    .execute(&mut **tx)
    .await?;
    if claimed.rows_affected() != 1 {
        return Ok(false);
    }
    if let Some(topic) = &plan.topic {
        put(
            tx,
            ctx,
            row.test_id,
            (FIELD_TOPIC, "", 0, 0),
            topic.value.as_str(),
            topic.confidence,
        )
        .await?;
    }
    for part in &plan.parts {
        if let Some(context) = &part.context {
            put(
                tx,
                ctx,
                row.test_id,
                (FIELD_CONTEXT, SKILL_LISTENING, part.part, 0),
                context.value.as_str(),
                context.confidence,
            )
            .await?;
        }
        if let Some(accent) = &part.accent {
            put(
                tx,
                ctx,
                row.test_id,
                (FIELD_ACCENT, SKILL_LISTENING, part.part, 0),
                accent.value.as_str(),
                accent.confidence,
            )
            .await?;
        }
    }
    for group in &plan.groups {
        let Some(question_type) = &group.question_type else {
            continue;
        };
        let first = first_questions
            .iter()
            .find(|(position, _)| *position == group.position)
            .and_then(|(_, first)| i16::try_from(*first).ok());
        let Some(first) = first else {
            continue;
        };
        put(
            tx,
            ctx,
            row.test_id,
            (FIELD_QUESTION_TYPE, SKILL_LISTENING, 0, first),
            question_type.value.as_str(),
            question_type.confidence,
        )
        .await?;
    }
    Ok(true)
}

async fn put(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    test_id: Uuid,
    key: (&str, &str, i16, i16),
    value: &str,
    confidence: Option<f32>,
) -> Result<(), sqlx::Error> {
    let (field, skill, part, first_question) = key;
    sqlx::query(
        "INSERT INTO test_labels (test_id, field, skill, part, first_question, source, value, \
             confidence, taxonomy_version, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'ai', $6, $7, $8, $9) \
         ON CONFLICT (test_id, field, skill, part, first_question, source) \
         DO UPDATE SET value = EXCLUDED.value, confidence = EXCLUDED.confidence, \
                       taxonomy_version = EXCLUDED.taxonomy_version, updated_at = EXCLUDED.updated_at",
    )
    .bind(test_id)
    .bind(field)
    .bind(skill)
    .bind(part)
    .bind(first_question)
    .bind(value)
    .bind(confidence)
    .bind(i32::try_from(TAXONOMY_VERSION).unwrap_or(i32::MAX))
    .bind(ctx.now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The version a running job may read: the job is the waiting one of this version and the test is
/// finished, not in the trash and not withdrawn. Anything else is `None`, with no hint why.
pub async fn readable_version(
    pool: &PgPool,
    version_id: Uuid,
    job_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT j.test_id FROM classify_jobs j \
         JOIN tests t ON t.id = j.test_id \
         JOIN section_versions v ON v.id = j.version_id \
         WHERE j.version_id = $1 AND j.job_id = $2 AND j.state = 'waiting' AND j.applied_at IS NULL \
           AND t.state = 'complete' AND t.deleted_at IS NULL AND t.withdrawn_at IS NULL \
           AND v.state = 'complete'",
    )
    .bind(version_id)
    .bind(job_id)
    .fetch_optional(pool)
    .await
}

#[derive(FromRow)]
struct UserLabel {
    field: String,
    part: i16,
    first_question: i16,
    value: String,
}

#[derive(FromRow)]
struct GroupMaterial {
    position: i32,
    part: i32,
    first_question: i32,
    last_question: i32,
    instruction: String,
}

/// What `import.classify` reads. The labels of a person are in it only so the classifier skips
/// them; an AI label never is. No answer, key, option, accepted form or evidence is read here.
pub async fn material(
    pool: &PgPool,
    test_id: Uuid,
    version_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let labels: Vec<UserLabel> = sqlx::query_as(
        "SELECT field, part, first_question, value FROM test_labels \
         WHERE test_id = $1 AND source = 'user'",
    )
    .bind(test_id)
    .fetch_all(pool)
    .await?;
    let user_value = |field: &str, part: i16, first: i16| -> Value {
        labels
            .iter()
            .find(|l| l.field == field && l.part == part && l.first_question == first)
            .map_or(Value::Null, |l| json!(l.value))
    };
    let mut conn = pool.acquire().await?;
    let sentences = best_sentences(&mut conn, version_id).await?;
    drop(conn);
    let groups: Vec<GroupMaterial> = sqlx::query_as(
        "SELECT position, part, first_question, last_question, instruction FROM question_groups \
         WHERE section_version_id = $1 ORDER BY position LIMIT $2",
    )
    .bind(version_id)
    .bind(i64::try_from(MAX_GROUPS).unwrap_or(40))
    .fetch_all(pool)
    .await?;
    let prompts: Vec<(i32, String)> = sqlx::query_as(
        "SELECT g.position, q.prompt FROM questions q JOIN question_groups g ON g.id = q.group_id \
         WHERE q.section_version_id = $1 ORDER BY g.position, q.number",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let mut part_numbers: Vec<i32> = sentences.keys().copied().collect();
    part_numbers.extend(groups.iter().map(|g| g.part));
    part_numbers.sort_unstable();
    part_numbers.dedup();
    part_numbers.truncate(MAX_PARTS);
    let parts: Vec<Value> = part_numbers
        .iter()
        .map(|part| {
            let short = i16::try_from(*part).unwrap_or(0);
            let list: Vec<Value> = sentences
                .get(part)
                .into_iter()
                .flatten()
                .take(MAX_SENTENCES_PER_PART)
                .enumerate()
                .map(|(index, s)| json!({"index": index, "text": cut(&s.text)}))
                .collect();
            json!({
                "part": part,
                "user_labels": {
                    "context": user_value(FIELD_CONTEXT, short, 0),
                    "accent": user_value(FIELD_ACCENT, short, 0),
                },
                "sentences": list,
            })
        })
        .collect();
    let groups: Vec<Value> = groups
        .iter()
        .map(|group| {
            let first = i16::try_from(group.first_question).unwrap_or(0);
            let samples: Vec<String> = prompts
                .iter()
                .filter(|(position, _)| *position == group.position)
                .take(MAX_SAMPLES)
                .map(|(_, prompt)| cut(prompt))
                .collect();
            json!({
                "group": group.position,
                "part": group.part,
                "first_number": group.first_question,
                "last_number": group.last_question,
                "instruction": cut(&group.instruction),
                "user_label": user_value(FIELD_QUESTION_TYPE, 0, first),
                "samples": samples,
            })
        })
        .collect();
    Ok(json!({
        "version_id": version_id,
        "skill": SKILL,
        "title": Value::Null,
        "user_labels": {"topic": user_value(FIELD_TOPIC, 0, 0)},
        "parts": parts,
        "groups": groups,
    }))
}
