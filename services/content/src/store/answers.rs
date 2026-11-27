//! The effective answers of one version, for grading.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::answers::{Source, effective};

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
