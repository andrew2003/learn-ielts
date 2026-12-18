//! The grammar map, lesson versions, exercises and each learner's mastery. Every query on a
//! learner's rows carries `user_id`. Lesson and exercise content is never logged. A lesson is
//! shown only in its `published` version. Answer keys leave only through `*_with_keys`.

use serde::Serialize;
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{Connection, PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use super::grammar_reports::not_reported;
use crate::grammar::{ExerciseKind, ExerciseState, LessonState, Mastery, Origin};

/// What can go wrong in a grammar store call.
#[derive(Debug, thiserror::Error)]
pub enum GrammarError {
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The database refused the row: a shape, a bound, a duplicate key or an unknown topic.
    #[error("the row was refused")]
    Rejected,
    #[error("the lesson cannot move there")]
    InvalidMove,
    #[error("not found")]
    NotFound,
    /// "Usable" is not written before slice 8.
    #[error("the level usable is not written yet")]
    UsableNotYet,
}

impl From<sqlx::Error> for GrammarError {
    fn from(error: sqlx::Error) -> Self {
        let refused = error
            .as_database_error()
            .and_then(|db| db.code())
            .is_some_and(|code| code.starts_with("23"));
        if refused {
            Self::Rejected
        } else {
            Self::Store(StoreError::Db(error))
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewTopic<'a> {
    pub code: &'a str,
    pub level: i16,
    pub position: i32,
    pub title_vi: &'a str,
    pub title_en: &'a str,
    pub error_codes: &'a [String],
    pub prerequisites: &'a [String],
}

/// Adds the topic, or updates titles, codes and position of the one with this code. The level
/// follows the code, so a changed level is refused.
pub async fn upsert_topic(
    conn: &mut PgConnection,
    topic: &NewTopic<'_>,
    now: OffsetDateTime,
) -> Result<(), GrammarError> {
    let updated = sqlx::query(
        "INSERT INTO grammar_topics \
         (code, level, position, title_vi, title_en, error_codes, prerequisites, \
          created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8) \
         ON CONFLICT (code) DO UPDATE SET position = EXCLUDED.position, \
          title_vi = EXCLUDED.title_vi, title_en = EXCLUDED.title_en, \
          error_codes = EXCLUDED.error_codes, prerequisites = EXCLUDED.prerequisites, \
          updated_at = EXCLUDED.updated_at \
         WHERE grammar_topics.level = EXCLUDED.level",
    )
    .bind(topic.code)
    .bind(topic.level)
    .bind(topic.position)
    .bind(topic.title_vi)
    .bind(topic.title_en)
    .bind(topic.error_codes)
    .bind(topic.prerequisites)
    .bind(now)
    .execute(conn)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(GrammarError::Rejected);
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct NewLesson<'a> {
    pub topic_code: &'a str,
    pub version: i32,
    pub origin: Origin,
    pub content: &'a Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    Created,
    /// This version of this topic is already stored.
    Exists,
}

/// Stores a draft lesson version.
pub async fn insert_lesson(
    conn: &mut PgConnection,
    lesson: &NewLesson<'_>,
    now: OffsetDateTime,
) -> Result<Inserted, GrammarError> {
    let done = sqlx::query(
        "INSERT INTO grammar_lessons (topic_code, version, state, origin, content, created_at) \
         VALUES ($1, $2, 'draft', $3, $4, $5) ON CONFLICT (topic_code, version) DO NOTHING",
    )
    .bind(lesson.topic_code)
    .bind(lesson.version)
    .bind(lesson.origin.as_str())
    .bind(Json(lesson.content))
    .bind(now)
    .execute(conn)
    .await?;
    Ok(if done.rows_affected() == 1 {
        Inserted::Created
    } else {
        Inserted::Exists
    })
}

/// What the three steps of the check and the release add to a version on its way.
#[derive(Debug, Clone, Copy, Default)]
pub struct Release<'a> {
    pub batch: Option<&'a str>,
    pub reviewer: Option<&'a str>,
    pub review_record: Option<&'a Value>,
}

/// Moves a version one step on. Publishing retires the version published before, in the same
/// transaction; two publishes of one topic run one after the other.
pub async fn move_lesson(
    conn: &mut PgConnection,
    topic_code: &str,
    version: i32,
    to: LessonState,
    now: OffsetDateTime,
    release: Release<'_>,
) -> Result<(), GrammarError> {
    let mut tx = conn.begin().await?;
    let locked = sqlx::query("SELECT code FROM grammar_topics WHERE code = $1 FOR UPDATE")
        .bind(topic_code)
        .fetch_optional(&mut *tx)
        .await?;
    if locked.is_none() {
        return Err(GrammarError::NotFound);
    }
    let current: Option<String> = sqlx::query_scalar(
        "SELECT state FROM grammar_lessons WHERE topic_code = $1 AND version = $2 FOR UPDATE",
    )
    .bind(topic_code)
    .bind(version)
    .fetch_optional(&mut *tx)
    .await?;
    let from = current.ok_or(GrammarError::NotFound)?;
    let from = LessonState::parse(&from).ok_or(StoreError::Corrupt)?;
    if !from.can_move_to(to) {
        return Err(GrammarError::InvalidMove);
    }
    if to == LessonState::Published {
        sqlx::query(
            "UPDATE grammar_lessons SET state = 'retired', retired_at = $2 \
             WHERE topic_code = $1 AND state = 'published'",
        )
        .bind(topic_code)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE grammar_lessons SET state = $3, \
         checked_at = CASE WHEN $3 = 'checked' THEN $4 ELSE checked_at END, \
         published_at = CASE WHEN $3 = 'published' THEN $4 ELSE published_at END, \
         retired_at = CASE WHEN $3 = 'retired' THEN $4 ELSE retired_at END, \
         batch = COALESCE($5, batch), reviewer = COALESCE($6, reviewer), \
         review_record = COALESCE($7, review_record) \
         WHERE topic_code = $1 AND version = $2",
    )
    .bind(topic_code)
    .bind(version)
    .bind(to.as_str())
    .bind(now)
    .bind(release.batch)
    .bind(release.reviewer)
    .bind(release.review_record.map(Json))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Lesson {
    pub topic_code: String,
    pub version: i32,
    pub state: LessonState,
    pub origin: Origin,
    pub content: Value,
    pub batch: Option<String>,
    pub published_at: Option<OffsetDateTime>,
}

fn lesson_from(row: &PgRow) -> Result<Lesson, StoreError> {
    let state: String = row.try_get("state")?;
    let origin: String = row.try_get("origin")?;
    let content: Json<Value> = row.try_get("content")?;
    Ok(Lesson {
        topic_code: row.try_get("topic_code")?,
        version: row.try_get("version")?,
        state: LessonState::parse(&state).ok_or(StoreError::Corrupt)?,
        origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
        content: content.0,
        batch: row.try_get("batch")?,
        published_at: row.try_get("published_at")?,
    })
}

/// The version learners see, if any.
pub async fn published_lesson(
    conn: &mut PgConnection,
    topic_code: &str,
) -> Result<Option<Lesson>, StoreError> {
    let row = sqlx::query(
        "SELECT topic_code, version, state, origin, content, batch, published_at \
         FROM grammar_lessons WHERE topic_code = $1 AND state = 'published'",
    )
    .bind(topic_code)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(lesson_from).transpose()
}

/// The learner's standing on one topic. No row means "not started".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MasteryRow {
    pub topic_code: String,
    pub level: Mastery,
    pub review_stage: i16,
    pub first_lesson_at: OffsetDateTime,
    pub level_changed_at: OffsetDateTime,
    pub next_review_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct MapEntry {
    pub code: String,
    pub level: i16,
    pub position: i32,
    pub title_vi: String,
    pub title_en: String,
    pub error_codes: Vec<String>,
    pub prerequisites: Vec<String>,
    /// A lesson is published. Without one the topic is "in preparation".
    pub available: bool,
    pub mastery: Option<Mastery>,
    pub next_review_at: Option<OffsetDateTime>,
}

/// Every topic in map order with whether it is available and this learner's level: one query.
pub async fn topic_map(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<MapEntry>, StoreError> {
    let rows = sqlx::query(
        "SELECT t.code, t.level, t.position, t.title_vi, t.title_en, t.error_codes, \
         t.prerequisites, m.level AS mastery, m.next_review_at, EXISTS (\
             SELECT 1 FROM grammar_lessons l \
             WHERE l.topic_code = t.code AND l.state = 'published') AS available \
         FROM grammar_topics t \
         LEFT JOIN grammar_mastery m ON m.topic_code = t.code AND m.user_id = $1 \
         ORDER BY t.position",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let mastery: Option<String> = row.try_get("mastery")?;
            Ok(MapEntry {
                code: row.try_get("code")?,
                level: row.try_get("level")?,
                position: row.try_get("position")?,
                title_vi: row.try_get("title_vi")?,
                title_en: row.try_get("title_en")?,
                error_codes: row.try_get("error_codes")?,
                prerequisites: row.try_get("prerequisites")?,
                available: row.try_get("available")?,
                mastery: mastery
                    .map(|text| Mastery::parse(&text).ok_or(StoreError::Corrupt))
                    .transpose()?,
                next_review_at: row.try_get("next_review_at")?,
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct NewExercise<'a> {
    pub exercise_id: Uuid,
    pub topic_code: &'a str,
    pub lesson_version: Option<i32>,
    pub source_ref: Option<&'a str>,
    pub kind: ExerciseKind,
    pub origin: Origin,
    pub state: ExerciseState,
    pub error_code: &'a str,
    pub content: &'a Value,
    pub content_hash: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExerciseInserted {
    Stored,
    /// The topic already has an exercise of this kind, hash and lesson version.
    Duplicate,
}

pub async fn insert_exercise(
    conn: &mut PgConnection,
    exercise: &NewExercise<'_>,
    now: OffsetDateTime,
) -> Result<ExerciseInserted, GrammarError> {
    let done = sqlx::query(
        "INSERT INTO grammar_exercises (exercise_id, topic_code, lesson_version, source_ref, \
         kind, origin, state, error_code, content, content_hash, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
         ON CONFLICT ON CONSTRAINT grammar_exercises_duplicate_key DO NOTHING",
    )
    .bind(exercise.exercise_id)
    .bind(exercise.topic_code)
    .bind(exercise.lesson_version)
    .bind(exercise.source_ref)
    .bind(exercise.kind.as_str())
    .bind(exercise.origin.as_str())
    .bind(exercise.state.as_str())
    .bind(exercise.error_code)
    .bind(Json(exercise.content))
    .bind(exercise.content_hash)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(if done.rows_affected() == 1 {
        ExerciseInserted::Stored
    } else {
        ExerciseInserted::Duplicate
    })
}

/// An exercise as the session builder sees it: no `accepted`, `distractors` or `explanation`.
#[derive(Debug, Clone, Serialize)]
pub struct ExerciseView {
    pub exercise_id: Uuid,
    pub topic_code: String,
    pub source_ref: Option<String>,
    pub kind: &'static str,
    pub origin: &'static str,
    pub error_code: String,
    pub content: Value,
}

/// An exercise with its keys, for the grader only. Never serialised to a learner.
#[derive(Debug, Clone)]
pub struct ExerciseRow {
    pub exercise_id: Uuid,
    pub topic_code: String,
    pub lesson_version: Option<i32>,
    pub source_ref: Option<String>,
    pub kind: ExerciseKind,
    pub origin: Origin,
    pub state: ExerciseState,
    pub error_code: String,
    pub content: Value,
    pub content_hash: String,
}

/// SQL: the exercise `e` is active and belongs to the published version of its topic's lesson
/// (or came later).
macro_rules! published_filter {
    () => {
        "e.state = 'active' \
    AND EXISTS (SELECT 1 FROM grammar_lessons p \
        WHERE p.topic_code = e.topic_code AND p.state = 'published') \
    AND (e.lesson_version IS NULL OR e.lesson_version = (SELECT p.version \
        FROM grammar_lessons p WHERE p.topic_code = e.topic_code AND p.state = 'published'))"
    };
}
pub(crate) use published_filter;

macro_rules! active_filter {
    () => {
        concat!("e.topic_code = $1 AND ", published_filter!())
    };
}

/// Active exercises of a topic with a published lesson: those that came with the published
/// version and the ones made later. The keys are cut out in the database.
pub async fn active_exercises(
    conn: &mut PgConnection,
    topic_code: &str,
    limit: i64,
) -> Result<Vec<ExerciseView>, StoreError> {
    let sql = concat!(
        "SELECT e.exercise_id, e.topic_code, e.source_ref, e.kind, e.origin, e.error_code, \
         e.content - 'accepted' - 'distractors' - 'explanation' AS content \
         FROM grammar_exercises e WHERE ",
        active_filter!(),
        " \
         ORDER BY e.created_at, e.exercise_id LIMIT $2"
    );
    let rows = sqlx::query(sql)
        .bind(topic_code)
        .bind(limit.clamp(1, 200))
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let origin: String = row.try_get("origin")?;
            let content: Json<Value> = row.try_get("content")?;
            Ok(ExerciseView {
                exercise_id: row.try_get("exercise_id")?,
                topic_code: row.try_get("topic_code")?,
                source_ref: row.try_get("source_ref")?,
                kind: ExerciseKind::parse(&kind)
                    .ok_or(StoreError::Corrupt)?
                    .as_str(),
                origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?.as_str(),
                error_code: row.try_get("error_code")?,
                content: content.0,
            })
        })
        .collect()
}

fn exercise_from(row: &PgRow) -> Result<ExerciseRow, StoreError> {
    let kind: String = row.try_get("kind")?;
    let origin: String = row.try_get("origin")?;
    let state: String = row.try_get("state")?;
    let content: Json<Value> = row.try_get("content")?;
    Ok(ExerciseRow {
        exercise_id: row.try_get("exercise_id")?,
        topic_code: row.try_get("topic_code")?,
        lesson_version: row.try_get("lesson_version")?,
        source_ref: row.try_get("source_ref")?,
        kind: ExerciseKind::parse(&kind).ok_or(StoreError::Corrupt)?,
        origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
        state: ExerciseState::parse(&state).ok_or(StoreError::Corrupt)?,
        error_code: row.try_get("error_code")?,
        content: content.0,
        content_hash: row.try_get("content_hash")?,
    })
}

macro_rules! row_columns {
    () => {
        "e.exercise_id, e.topic_code, e.lesson_version, e.source_ref, e.kind, \
    e.origin, e.state, e.error_code, e.content, e.content_hash"
    };
}

/// The same exercises as `active_exercises`, with the keys, for the grader.
pub async fn active_exercises_with_keys(
    conn: &mut PgConnection,
    topic_code: &str,
    limit: i64,
) -> Result<Vec<ExerciseRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        row_columns!(),
        " FROM grammar_exercises e WHERE ",
        active_filter!(),
        " \
         ORDER BY e.created_at, e.exercise_id LIMIT $2"
    );
    let rows = sqlx::query(sql)
        .bind(topic_code)
        .bind(limit.clamp(1, 200))
        .fetch_all(conn)
        .await?;
    rows.iter().map(exercise_from).collect()
}

/// One exercise with its keys, whatever its state.
pub async fn exercise_with_keys(
    conn: &mut PgConnection,
    exercise_id: Uuid,
) -> Result<Option<ExerciseRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        row_columns!(),
        " FROM grammar_exercises e WHERE e.exercise_id = $1"
    );
    let row = sqlx::query(sql)
        .bind(exercise_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(exercise_from).transpose()
}

pub async fn set_exercise_state(
    conn: &mut PgConnection,
    exercise_id: Uuid,
    state: ExerciseState,
) -> Result<(), GrammarError> {
    let done = sqlx::query("UPDATE grammar_exercises SET state = $2 WHERE exercise_id = $1")
        .bind(exercise_id)
        .bind(state.as_str())
        .execute(conn)
        .await?;
    if done.rows_affected() == 0 {
        return Err(GrammarError::NotFound);
    }
    Ok(())
}

fn mastery_from(row: &PgRow) -> Result<MasteryRow, StoreError> {
    let level: String = row.try_get("level")?;
    Ok(MasteryRow {
        topic_code: row.try_get("topic_code")?,
        level: Mastery::parse(&level).ok_or(StoreError::Corrupt)?,
        review_stage: row.try_get("review_stage")?,
        first_lesson_at: row.try_get("first_lesson_at")?,
        level_changed_at: row.try_get("level_changed_at")?,
        next_review_at: row.try_get("next_review_at")?,
    })
}

macro_rules! mastery_columns {
    () => {
        "topic_code, level, review_stage, first_lesson_at, \
    level_changed_at, next_review_at"
    };
}

pub async fn mastery(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
) -> Result<Option<MasteryRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        mastery_columns!(),
        " FROM grammar_mastery WHERE user_id = $1 AND topic_code = $2"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(topic_code)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(mastery_from).transpose()
}

#[derive(Debug, Clone, Copy)]
pub struct PutMastery<'a> {
    pub topic_code: &'a str,
    pub level: Mastery,
    pub review_stage: i16,
    pub next_review_at: Option<OffsetDateTime>,
}

/// Sets the learner's level and review position. The first call also sets the first lesson
/// time; `level_changed_at` moves only when the level does.
pub async fn put_mastery(
    conn: &mut PgConnection,
    user_id: Uuid,
    put: &PutMastery<'_>,
    now: OffsetDateTime,
) -> Result<MasteryRow, GrammarError> {
    if put.level == Mastery::Usable {
        return Err(GrammarError::UsableNotYet);
    }
    let sql = concat!(
        "INSERT INTO grammar_mastery (user_id, topic_code, level, review_stage, first_lesson_at, \
         level_changed_at, next_review_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $5, $6, $5) \
         ON CONFLICT (user_id, topic_code) DO UPDATE SET \
          level_changed_at = CASE WHEN grammar_mastery.level <> EXCLUDED.level \
              THEN EXCLUDED.updated_at ELSE grammar_mastery.level_changed_at END, \
          level = EXCLUDED.level, review_stage = EXCLUDED.review_stage, \
          next_review_at = EXCLUDED.next_review_at, updated_at = EXCLUDED.updated_at \
         RETURNING ",
        mastery_columns!(),
        ""
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(put.topic_code)
        .bind(put.level.as_str())
        .bind(put.review_stage)
        .bind(now)
        .bind(put.next_review_at)
        .fetch_one(conn)
        .await?;
    Ok(mastery_from(&row)?)
}

#[derive(Debug, Clone, Copy)]
pub struct NewResult<'a> {
    pub result_id: Uuid,
    pub topic_code: &'a str,
    pub study_day: Date,
    pub answered: i16,
    pub correct: i16,
}

/// One finished lesson or review round. A repeated `result_id` is stored once.
pub async fn record_review_result(
    conn: &mut PgConnection,
    user_id: Uuid,
    result: &NewResult<'_>,
    now: OffsetDateTime,
) -> Result<(), GrammarError> {
    sqlx::query(
        "INSERT INTO grammar_review_results \
         (result_id, user_id, topic_code, study_day, answered, correct, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (result_id) DO NOTHING",
    )
    .bind(result.result_id)
    .bind(user_id)
    .bind(result.topic_code)
    .bind(result.study_day)
    .bind(result.answered)
    .bind(result.correct)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewResult {
    pub result_id: Uuid,
    pub study_day: Date,
    pub answered: i16,
    pub correct: i16,
    pub created_at: OffsetDateTime,
}

/// The newest results of the learner on a topic, newest first, at most `limit` (up to 20).
pub async fn recent_results(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
    limit: i64,
) -> Result<Vec<ReviewResult>, StoreError> {
    let rows = sqlx::query(
        "SELECT result_id, study_day, answered, correct, created_at FROM grammar_review_results \
         WHERE user_id = $1 AND topic_code = $2 \
         ORDER BY created_at DESC, result_id DESC LIMIT $3",
    )
    .bind(user_id)
    .bind(topic_code)
    .bind(limit.clamp(1, 20))
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(ReviewResult {
                result_id: row.try_get("result_id")?,
                study_day: row.try_get("study_day")?,
                answered: row.try_get("answered")?,
                correct: row.try_get("correct")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
}

/// What a session needs of a topic: its level and its error codes.
#[derive(Debug, Clone)]
pub struct TopicRow {
    pub level: i16,
    pub error_codes: Vec<String>,
}

pub async fn topic(conn: &mut PgConnection, code: &str) -> Result<Option<TopicRow>, StoreError> {
    let row = sqlx::query("SELECT level, error_codes FROM grammar_topics WHERE code = $1")
        .bind(code)
        .fetch_optional(conn)
        .await?;
    row.map(|row| {
        Ok(TopicRow {
            level: row.try_get("level")?,
            error_codes: row.try_get("error_codes")?,
        })
    })
    .transpose()
}

/// An exercise a session may ask, with when the learner last answered it.
#[derive(Debug, Clone, Copy)]
pub struct PoolEntry {
    pub exercise_id: Uuid,
    pub kind: ExerciseKind,
    pub last_answered: Option<OffsetDateTime>,
}

/// The exercises a practice round of the topic may ask: the active ones of the published
/// version and the ones made later, without the own-sentence rows, each with the time of the
/// learner's latest counted answer to it. `only` keeps one kind.
pub async fn practice_pool(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
    only: Option<ExerciseKind>,
) -> Result<Vec<PoolEntry>, StoreError> {
    let sql = concat!(
        "SELECT e.exercise_id, e.kind, l.last_answered \
         FROM grammar_exercises e \
         LEFT JOIN (SELECT exercise_id, max(created_at) AS last_answered \
             FROM grammar_answers a WHERE a.user_id = $2 AND a.counted AND ",
        not_reported!(),
        " GROUP BY exercise_id) l \
             ON l.exercise_id = e.exercise_id \
         WHERE ",
        active_filter!(),
        " AND NOT EXISTS (SELECT 1 FROM grammar_exercise_reports r \
             WHERE r.user_id = $2 AND r.exercise_id = e.exercise_id) \
         AND e.kind <> 'own_sentence' AND ($3::text IS NULL OR e.kind = $3) \
         ORDER BY e.created_at, e.exercise_id"
    );
    let rows = sqlx::query(sql)
        .bind(topic_code)
        .bind(user_id)
        .bind(only.map(ExerciseKind::as_str))
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            Ok(PoolEntry {
                exercise_id: row.try_get("exercise_id")?,
                kind: ExerciseKind::parse(&kind).ok_or(StoreError::Corrupt)?,
                last_answered: row.try_get("last_answered")?,
            })
        })
        .collect()
}

/// One stored version of a lesson, in any state.
pub async fn lesson_version(
    conn: &mut PgConnection,
    topic_code: &str,
    version: i32,
) -> Result<Option<Lesson>, StoreError> {
    let row = sqlx::query(
        "SELECT topic_code, version, state, origin, content, batch, published_at \
         FROM grammar_lessons WHERE topic_code = $1 AND version = $2",
    )
    .bind(topic_code)
    .bind(version)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(lesson_from).transpose()
}

/// What is stored for one exercise that came with a lesson version.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionExercise {
    pub source_ref: String,
    pub kind: String,
    pub origin: Origin,
    pub error_code: String,
    pub content: Value,
    pub content_hash: String,
}

/// The exercises that came with one lesson version, by `source_ref`.
pub async fn version_exercises(
    conn: &mut PgConnection,
    topic_code: &str,
    version: i32,
) -> Result<Vec<VersionExercise>, StoreError> {
    let rows = sqlx::query(
        "SELECT source_ref, kind, origin, error_code, content, content_hash \
         FROM grammar_exercises \
         WHERE topic_code = $1 AND lesson_version = $2 AND source_ref IS NOT NULL \
         AND kind <> 'own_sentence' \
         ORDER BY source_ref",
    )
    .bind(topic_code)
    .bind(version)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let origin: String = row.try_get("origin")?;
            let content: Json<Value> = row.try_get("content")?;
            Ok(VersionExercise {
                source_ref: row.try_get("source_ref")?,
                kind: row.try_get("kind")?,
                origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
                error_code: row.try_get("error_code")?,
                content: content.0,
                content_hash: row.try_get("content_hash")?,
            })
        })
        .collect()
}

/// One line of the lesson overview: where a version is and how many exercises it brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonOverview {
    pub topic_code: String,
    pub version: i32,
    pub state: LessonState,
    pub batch: Option<String>,
    pub exercise_count: i64,
}

pub async fn lesson_overview(conn: &mut PgConnection) -> Result<Vec<LessonOverview>, StoreError> {
    let rows = sqlx::query(
        "SELECT l.topic_code, l.version, l.state, l.batch, \
         (SELECT count(*) FROM grammar_exercises e \
          WHERE e.topic_code = l.topic_code AND e.lesson_version = l.version \
          AND e.kind <> 'own_sentence') AS exercises \
         FROM grammar_lessons l JOIN grammar_topics t ON t.code = l.topic_code \
         ORDER BY t.position, l.version",
    )
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let state: String = row.try_get("state")?;
            Ok(LessonOverview {
                topic_code: row.try_get("topic_code")?,
                version: row.try_get("version")?,
                state: LessonState::parse(&state).ok_or(StoreError::Corrupt)?,
                batch: row.try_get("batch")?,
                exercise_count: row.try_get("exercises")?,
            })
        })
        .collect()
}

/// The highest version of a topic that waits in `checked`.
pub async fn latest_checked_version(
    conn: &mut PgConnection,
    topic_code: &str,
) -> Result<Option<i32>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT max(version) FROM grammar_lessons WHERE topic_code = $1 AND state = 'checked'",
    )
    .bind(topic_code)
    .fetch_one(conn)
    .await?)
}

/// Moves the stored positions of these topics out of the way (negative), so a load that puts
/// topics in a new order does not meet its own unique key half way.
pub async fn park_positions(conn: &mut PgConnection, codes: &[String]) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_topics SET position = -position WHERE code = ANY($1) AND position > 0",
    )
    .bind(codes)
    .execute(conn)
    .await?;
    Ok(())
}
