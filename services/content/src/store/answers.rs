//! The effective answers of one version, for grading.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::answers::{Source, effective};
use crate::domain::playback::{mark_to_play, plan};
use crate::store::tree::{load_audio, load_edits};

/// One question's effective answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveAnswer {
    pub question_id: Uuid,
    pub number: i32,
    pub accepted: Vec<String>,
    pub source: Source,
    pub group: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    pub id: Uuid,
    pub questions: Vec<i32>,
    pub accepted_set: Vec<String>,
    pub order: String,
}

#[derive(sqlx::FromRow)]
struct AnswerRow {
    question_id: Uuid,
    number: i32,
    source: String,
    accepted: Value,
    created_by: Option<Uuid>,
    answer_group_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct RawGroup {
    id: Uuid,
    questions: Vec<i32>,
    accepted_set: Value,
    ordering: String,
}

fn strings(value: Value) -> Vec<String> {
    serde_json::from_value(value).unwrap_or_default()
}

#[derive(Default)]
struct Candidates {
    user: Option<Vec<String>>,
    original: Option<Vec<String>>,
    ai: Option<Vec<String>>,
    group: Option<Uuid>,
    number: i32,
}

/// The answer that counts for each question of the version, for `user_id`: their own correction
/// first, then the original, then the AI's. A question with no answer is left out. One query for
/// answers and one for groups, whatever the number of questions.
pub async fn effective_answers(
    pool: &PgPool,
    version_id: Uuid,
    user_id: Uuid,
) -> Result<(Vec<EffectiveAnswer>, Vec<GroupRow>), sqlx::Error> {
    let rows: Vec<AnswerRow> = sqlx::query_as(
        "SELECT q.id AS question_id, q.number, a.source, a.accepted, a.created_by, \
                a.answer_group_id \
         FROM questions q JOIN answers a ON a.question_id = q.id AND a.superseded_at IS NULL \
         WHERE q.section_version_id = $1 ORDER BY q.number, a.created_at, a.id",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let mut by_question: BTreeMap<Uuid, Candidates> = BTreeMap::new();
    for row in rows {
        let found = by_question.entry(row.question_id).or_default();
        found.number = row.number;
        found.group = found.group.or(row.answer_group_id);
        let accepted = Some(strings(row.accepted)).filter(|list| !list.is_empty());
        match Source::parse(&row.source) {
            Some(Source::User) if row.created_by == Some(user_id) => found.user = accepted,
            Some(Source::Original) => found.original = accepted,
            Some(Source::Ai) => found.ai = accepted,
            _ => {}
        }
    }
    let mut answers: Vec<EffectiveAnswer> = by_question
        .into_iter()
        .filter_map(|(question_id, found)| {
            let (source, accepted) = effective(
                found.user.as_deref(),
                found.original.as_deref(),
                found.ai.as_deref(),
            )?;
            Some(EffectiveAnswer {
                question_id,
                number: found.number,
                accepted: accepted.to_vec(),
                source,
                group: found.group,
            })
        })
        .collect();
    answers.sort_by_key(|answer| answer.number);
    let groups: Vec<RawGroup> = sqlx::query_as(
        "SELECT id, questions, accepted_set, ordering FROM answer_groups \
         WHERE section_version_id = $1 ORDER BY id",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    let groups = groups
        .into_iter()
        .map(|group| GroupRow {
            id: group.id,
            questions: group.questions,
            accepted_set: strings(group.accepted_set),
            order: group.ordering,
        })
        .collect();
    Ok((answers, groups))
}

/// The evidence of a question with its marks on the play timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayEvidence {
    pub text: String,
    pub times: Option<(i32, i32)>,
}

#[derive(sqlx::FromRow)]
struct EvidenceRow {
    question_id: Uuid,
    part: i32,
    text: String,
    start_ms: Option<i32>,
    end_ms: Option<i32>,
}

/// The evidence of every question of the version, by question id. Three queries whatever the
/// number of questions: the evidence, the audio files and the edits; a plan is built once per
/// part. A mark that is cut away entirely keeps its text and has no times.
pub async fn version_evidence(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<BTreeMap<Uuid, PlayEvidence>, sqlx::Error> {
    let rows: Vec<EvidenceRow> = sqlx::query_as(
        "SELECT q.id AS question_id, q.part, e.text, e.start_ms, e.end_ms \
         FROM question_evidence e JOIN questions q ON q.id = e.question_id \
         WHERE q.section_version_id = $1",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(BTreeMap::new());
    }
    let audio = load_audio(pool, version_id).await?;
    let edits = load_edits(pool, version_id).await?;
    let parts: BTreeSet<i32> = rows.iter().map(|row| row.part).collect();
    let plans: BTreeMap<i32, _> = parts
        .into_iter()
        .map(|part| (part, plan(&audio, &edits, part)))
        .collect();
    Ok(rows
        .into_iter()
        .map(|row| {
            let times = match (row.start_ms, row.end_ms, plans.get(&row.part)) {
                (Some(start), Some(end), Some(plan)) => {
                    mark_to_play(&plan.segments, i64::from(start), i64::from(end)).and_then(
                        |(from, to)| Some((i32::try_from(from).ok()?, i32::try_from(to).ok()?)),
                    )
                }
                _ => None,
            };
            (
                row.question_id,
                PlayEvidence {
                    text: row.text,
                    times,
                },
            )
        })
        .collect())
}
