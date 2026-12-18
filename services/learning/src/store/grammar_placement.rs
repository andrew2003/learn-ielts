//! The grammar level check of each learner. Every query carries `user_id`. Only counts are kept:
//! the answers a learner gave are graded and thrown away.

use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use super::grammar::published_filter;
use super::grammar_sessions::{KeyedExercise, SessionExercise, keyed_from};
use crate::grammar::placement::Candidate;
use crate::grammar::{ExerciseKind, Origin};

/// The kinds the check asks: one answer, graded by rule.
pub const KINDS: [ExerciseKind; 3] = [
    ExerciseKind::ChooseAnswer,
    ExerciseKind::FillBlank,
    ExerciseKind::VerbForm,
];

/// Where the check stands for a learner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub state: String,
    pub level: Option<i16>,
    pub question_ids: Vec<Uuid>,
}

fn placement_from(row: &PgRow) -> Result<Placement, StoreError> {
    Ok(Placement {
        state: row.try_get("state")?,
        level: row.try_get("level")?,
        question_ids: row.try_get("question_ids")?,
    })
}

/// The learner's check, if it was ever read.
pub async fn find(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<Placement>, StoreError> {
    let row =
        sqlx::query("SELECT state, level, question_ids FROM grammar_placements WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(conn)
            .await?;
    row.as_ref().map(placement_from).transpose()
}

/// The same, and nobody else can change the row until the transaction ends.
pub async fn lock(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<Placement>, StoreError> {
    let row = sqlx::query(
        "SELECT state, level, question_ids FROM grammar_placements \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(placement_from).transpose()
}

/// Stores the first state of the check; a row that is already there stays.
pub async fn insert_if_absent(
    conn: &mut PgConnection,
    user_id: Uuid,
    state: &str,
    question_ids: &[Uuid],
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO grammar_placements (user_id, state, question_ids, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $4) ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(state)
    .bind(question_ids)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes the result of the check.
pub async fn finish(
    conn: &mut PgConnection,
    user_id: Uuid,
    state: &str,
    level: Option<i16>,
    counts: (i16, i16),
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_placements SET state = $2, level = $3, asked = $4, correct = $5, \
         updated_at = $6 WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(state)
    .bind(level)
    .bind(counts.0)
    .bind(counts.1)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The level where the next new lesson starts: the level of the check, 1 when it was skipped
/// or not taken. It never blocks or hides a topic.
pub async fn effective_level(conn: &mut PgConnection, user_id: Uuid) -> Result<u8, StoreError> {
    let level: Option<Option<i16>> =
        sqlx::query_scalar("SELECT level FROM grammar_placements WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(conn)
            .await?;
    Ok(level
        .flatten()
        .and_then(|level| u8::try_from(level).ok())
        .unwrap_or(1))
}

/// Exercises the check may ask this learner, across all topics.
pub async fn candidates(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Candidate>, StoreError> {
    let sql = concat!(
        "SELECT e.exercise_id, e.topic_code, t.level \
         FROM grammar_exercises e JOIN grammar_topics t ON t.code = e.topic_code \
         WHERE ",
        published_filter!(),
        " AND e.kind = ANY($2) \
         AND NOT EXISTS (SELECT 1 FROM grammar_exercise_reports r \
             WHERE r.user_id = $1 AND r.exercise_id = e.exercise_id) \
         ORDER BY e.exercise_id"
    );
    let rows = sqlx::query(sql)
        .bind(user_id)
        .bind(KINDS.map(|kind| kind.as_str().to_owned()).to_vec())
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            let level: i16 = row.try_get("level")?;
            Ok(Candidate {
                exercise_id: row.try_get("exercise_id")?,
                topic_code: row.try_get("topic_code")?,
                level: u8::try_from(level).map_err(|_| StoreError::Corrupt)?,
            })
        })
        .collect()
}

/// The questions as the learner may see them (keys cut), in the order of `ids`; the ones the
/// learner reported are left out.
pub async fn questions(
    conn: &mut PgConnection,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<SessionExercise>, StoreError> {
    let rows = sqlx::query(
        "SELECT e.exercise_id, e.kind, e.origin, \
         e.content - 'accepted' - 'distractors' - 'explanation' AS content \
         FROM grammar_exercises e \
         WHERE e.exercise_id = ANY($2) \
         AND NOT EXISTS (SELECT 1 FROM grammar_exercise_reports r \
             WHERE r.user_id = $1 AND r.exercise_id = e.exercise_id) \
         ORDER BY array_position($2, e.exercise_id)",
    )
    .bind(user_id)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let origin: String = row.try_get("origin")?;
            let content: Json<serde_json::Value> = row.try_get("content")?;
            Ok(SessionExercise {
                exercise_id: row.try_get("exercise_id")?,
                kind: ExerciseKind::parse(&kind).ok_or(StoreError::Corrupt)?,
                origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
                content: content.0,
                order_keys: Vec::new(),
            })
        })
        .collect()
}

/// A question with its keys and its level, for the grader only.
pub struct GradedQuestion {
    pub keyed: KeyedExercise,
    pub level: u8,
}

/// The shown questions with keys, in the order of `ids`.
pub async fn graded_questions(
    conn: &mut PgConnection,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<GradedQuestion>, StoreError> {
    let rows = sqlx::query(
        "SELECT e.exercise_id, e.kind, e.error_code, e.content, t.level \
         FROM grammar_exercises e JOIN grammar_topics t ON t.code = e.topic_code \
         WHERE e.exercise_id = ANY($2) \
         AND NOT EXISTS (SELECT 1 FROM grammar_exercise_reports r \
             WHERE r.user_id = $1 AND r.exercise_id = e.exercise_id) \
         ORDER BY array_position($2, e.exercise_id)",
    )
    .bind(user_id)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let level: i16 = row.try_get("level")?;
            Ok(GradedQuestion {
                keyed: keyed_from(row)?,
                level: u8::try_from(level).map_err(|_| StoreError::Corrupt)?,
            })
        })
        .collect()
}
