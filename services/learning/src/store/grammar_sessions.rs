//! Grammar sessions, the exercises they ask and the learner's answers. Every query on a
//! learner's rows carries `user_id`. The values a learner typed, the comments on them and the
//! accepted answers are never logged. An exercise leaves this module without its keys, except
//! through [`keyed_exercise`] and the stored answers (the keys are shown with an answer).

use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use super::grammar::GrammarError;
use super::grammar_reports::not_reported;
use crate::grammar::{ExerciseKind, LessonStep, Origin, SessionMode};

/// The source references of the two own-sentence rows of a lesson version.
pub const OWN_SENTENCE_REFS: [&str; 2] = ["USE-1", "USE-2"];

/// How long a claim on an answer's feedback lasts, in seconds.
pub const LEASE_SECONDS: i64 = 10;

/// Serialises everything that starts or finishes a session of one learner on one topic.
pub async fn lock_topic(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.grammar'), hashtext($1))")
        .bind(format!("{user_id}:{topic_code}"))
        .execute(conn)
        .await?;
    Ok(())
}

/// The key of an own-sentence row: unique per topic, version and place, never an exercise hash.
fn own_sentence_key(topic_code: &str, version: i32, place: usize) -> String {
    let digest = Sha256::digest(format!("own_sentence:{topic_code}:{version}:{place}").as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a new own-sentence row is made of.
#[derive(Debug, Clone)]
pub struct OwnSentenceRows<'a> {
    pub topic_code: &'a str,
    pub version: i32,
    pub origin: Origin,
    pub error_code: &'a str,
    /// The task of the lesson, shown as the instruction.
    pub instruction: &'a Value,
    pub ids: [Uuid; 2],
}

/// The two own-sentence rows of a lesson version, made when the first session of that version
/// starts. Two sessions starting at once end with exactly two rows.
pub async fn ensure_own_sentence_rows(
    conn: &mut PgConnection,
    rows: &OwnSentenceRows<'_>,
    now: OffsetDateTime,
) -> Result<Vec<Uuid>, GrammarError> {
    for (index, source_ref) in OWN_SENTENCE_REFS.iter().enumerate() {
        let content = serde_json::json!({
            "instruction": rows.instruction,
            "text": null,
            "options": [],
            "pieces": [],
            "accepted": [],
            "distractors": [],
            "explanation": {"vi": "", "en": ""},
        });
        sqlx::query(
            "INSERT INTO grammar_exercises (exercise_id, topic_code, lesson_version, source_ref, \
             kind, origin, state, error_code, content, content_hash, created_at) \
             VALUES ($1, $2, $3, $4, 'own_sentence', $5, 'active', $6, $7, $8, $9) \
             ON CONFLICT DO NOTHING",
        )
        .bind(rows.ids[index])
        .bind(rows.topic_code)
        .bind(rows.version)
        .bind(source_ref)
        .bind(rows.origin.as_str())
        .bind(rows.error_code)
        .bind(Json(&content))
        .bind(own_sentence_key(rows.topic_code, rows.version, index + 1))
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT exercise_id FROM grammar_exercises \
         WHERE topic_code = $1 AND lesson_version = $2 AND kind = 'own_sentence' \
         AND source_ref = ANY($3) ORDER BY source_ref",
    )
    .bind(rows.topic_code)
    .bind(rows.version)
    .bind(OWN_SENTENCE_REFS.map(str::to_owned).to_vec())
    .fetch_all(conn)
    .await?;
    Ok(ids)
}

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub session_id: Uuid,
    pub topic_code: String,
    pub mode: SessionMode,
    pub lesson_version: i32,
    pub step: LessonStep,
    pub finished: bool,
    pub summary: Option<Value>,
}

macro_rules! session_columns {
    () => {
        "session_id, topic_code, mode, lesson_version, step, state, summary"
    };
}

fn session_from(row: &PgRow) -> Result<SessionRow, StoreError> {
    let mode: String = row.try_get("mode")?;
    let step: String = row.try_get("step")?;
    let state: String = row.try_get("state")?;
    let summary: Option<Json<Value>> = row.try_get("summary")?;
    Ok(SessionRow {
        session_id: row.try_get("session_id")?,
        topic_code: row.try_get("topic_code")?,
        mode: SessionMode::parse(&mode).ok_or(StoreError::Corrupt)?,
        lesson_version: row.try_get("lesson_version")?,
        step: LessonStep::parse(&step).ok_or(StoreError::Corrupt)?,
        finished: state == "finished",
        summary: summary.map(|json| json.0),
    })
}

/// The caller's own session; another person's is the same as none.
pub async fn session(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM grammar_sessions WHERE user_id = $1 AND session_id = $2"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(session_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

/// The same, and nobody else can change the row until the transaction ends.
pub async fn lock_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM grammar_sessions WHERE user_id = $1 AND session_id = $2 FOR UPDATE"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(session_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

/// The open session of this learner on the topic in this mode.
pub async fn open_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
    mode: SessionMode,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM grammar_sessions \
         WHERE user_id = $1 AND topic_code = $2 AND mode = $3 AND state = 'open'"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(topic_code)
        .bind(mode.as_str())
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

#[derive(Debug, Clone, Copy)]
pub struct NewSession<'a> {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub topic_code: &'a str,
    pub mode: SessionMode,
    pub lesson_version: i32,
    pub step: LessonStep,
}

/// Stores a session with its exercises in the order given (at most 20).
pub async fn insert_session(
    conn: &mut PgConnection,
    session: &NewSession<'_>,
    exercise_ids: &[Uuid],
    now: OffsetDateTime,
) -> Result<(), GrammarError> {
    sqlx::query(
        "INSERT INTO grammar_sessions (session_id, user_id, topic_code, mode, lesson_version, \
         step, state, started_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, 'open', $7, $7)",
    )
    .bind(session.session_id)
    .bind(session.user_id)
    .bind(session.topic_code)
    .bind(session.mode.as_str())
    .bind(session.lesson_version)
    .bind(session.step.as_str())
    .bind(now)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO grammar_session_exercises (session_id, position, exercise_id) \
         SELECT $1, (item.place - 1)::smallint, item.exercise_id \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS item (exercise_id, place)",
    )
    .bind(session.session_id)
    .bind(exercise_ids)
    .execute(conn)
    .await?;
    Ok(())
}

/// An exercise of a session as the learner may see it: the keys are cut in the query. For a
/// `reorder` the accepted sentences come along in `order_keys` only so that a shuffled order that
/// happens to be right can be avoided; they are never serialised.
#[derive(Debug, Clone)]
pub struct SessionExercise {
    pub exercise_id: Uuid,
    pub kind: ExerciseKind,
    pub origin: Origin,
    pub content: Value,
    pub order_keys: Vec<String>,
}

pub async fn session_exercises(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Vec<SessionExercise>, StoreError> {
    let rows = sqlx::query(
        "SELECT e.exercise_id, e.kind, e.origin, \
         e.content - 'accepted' - 'distractors' - 'explanation' AS content, \
         CASE WHEN e.kind = 'reorder' THEN e.content -> 'accepted' END AS order_keys \
         FROM grammar_session_exercises se \
         JOIN grammar_sessions s ON s.session_id = se.session_id AND s.user_id = $1 \
         JOIN grammar_exercises e ON e.exercise_id = se.exercise_id \
         WHERE se.session_id = $2 ORDER BY se.position",
    )
    .bind(user_id)
    .bind(session_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let origin: String = row.try_get("origin")?;
            let content: Json<Value> = row.try_get("content")?;
            let keys: Option<Json<Vec<String>>> = row.try_get("order_keys")?;
            Ok(SessionExercise {
                exercise_id: row.try_get("exercise_id")?,
                kind: ExerciseKind::parse(&kind).ok_or(StoreError::Corrupt)?,
                origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
                content: content.0,
                order_keys: keys.map(|json| json.0).unwrap_or_default(),
            })
        })
        .collect()
}

/// An exercise of a session with its keys, for the grader only.
#[derive(Debug, Clone)]
pub struct KeyedExercise {
    pub exercise_id: Uuid,
    pub kind: ExerciseKind,
    pub error_code: String,
    pub pieces: Vec<String>,
    pub accepted: Vec<String>,
    pub explanation: Value,
}

fn strings_of(content: &Value, key: &str) -> Result<Vec<String>, StoreError> {
    match content.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or(StoreError::Corrupt))
            .collect(),
        Some(_) => Err(StoreError::Corrupt),
    }
}

/// The exercise, if it is one of this session's.
pub async fn keyed_exercise(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    exercise_id: Uuid,
) -> Result<Option<KeyedExercise>, StoreError> {
    let row = sqlx::query(
        "SELECT e.exercise_id, e.kind, e.error_code, e.content \
         FROM grammar_session_exercises se \
         JOIN grammar_sessions s ON s.session_id = se.session_id AND s.user_id = $1 \
         JOIN grammar_exercises e ON e.exercise_id = se.exercise_id \
         WHERE se.session_id = $2 AND se.exercise_id = $3",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(exercise_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(keyed_from).transpose()
}

/// A `KeyedExercise` from a row of `exercise_id, kind, error_code, content`.
pub(super) fn keyed_from(row: &PgRow) -> Result<KeyedExercise, StoreError> {
    let kind: String = row.try_get("kind")?;
    let content: Json<Value> = row.try_get("content")?;
    Ok(KeyedExercise {
        exercise_id: row.try_get("exercise_id")?,
        kind: ExerciseKind::parse(&kind).ok_or(StoreError::Corrupt)?,
        error_code: row.try_get("error_code")?,
        pieces: strings_of(&content.0, "pieces")?,
        accepted: strings_of(&content.0, "accepted")?,
        explanation: content.0.get("explanation").cloned().unwrap_or(Value::Null),
    })
}

/// One answer as stored, with the keys of its exercise (shown together with the answer).
#[derive(Debug, Clone)]
pub struct AnswerRow {
    pub answer_id: Uuid,
    pub session_id: Uuid,
    pub exercise_id: Uuid,
    pub value: Value,
    pub correct: Option<bool>,
    pub error_code: Option<String>,
    pub feedback_state: Option<String>,
    pub feedback: Option<Value>,
    pub disputed: bool,
    pub accepted: Vec<String>,
    pub explanation: Value,
}

macro_rules! answer_select {
    () => {
        "SELECT a.answer_id, a.session_id, a.exercise_id, a.value, a.correct, \
    a.error_code, a.feedback_state, a.feedback, a.disputed_at, \
    e.content -> 'accepted' AS accepted, e.content -> 'explanation' AS explanation \
    FROM grammar_answers a JOIN grammar_exercises e ON e.exercise_id = a.exercise_id"
    };
}

fn answer_from(row: &PgRow) -> Result<AnswerRow, StoreError> {
    let value: Json<Value> = row.try_get("value")?;
    let feedback: Option<Json<Value>> = row.try_get("feedback")?;
    let accepted: Option<Json<Value>> = row.try_get("accepted")?;
    let explanation: Option<Json<Value>> = row.try_get("explanation")?;
    let disputed: Option<OffsetDateTime> = row.try_get("disputed_at")?;
    let accepted = match accepted.map(|json| json.0) {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or(StoreError::Corrupt))
            .collect::<Result<Vec<_>, _>>()?,
        _ => Vec::new(),
    };
    Ok(AnswerRow {
        answer_id: row.try_get("answer_id")?,
        session_id: row.try_get("session_id")?,
        exercise_id: row.try_get("exercise_id")?,
        value: value.0,
        correct: row.try_get("correct")?,
        error_code: row.try_get("error_code")?,
        feedback_state: row.try_get("feedback_state")?,
        feedback: feedback.map(|json| json.0),
        disputed: disputed.is_some(),
        accepted,
        explanation: explanation.map_or(Value::Null, |json| json.0),
    })
}

/// The answers of a session in the order they were given.
pub async fn answers(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Vec<AnswerRow>, StoreError> {
    let sql = concat!(
        answer_select!(),
        " WHERE a.user_id = $1 AND a.session_id = $2 ORDER BY a.created_at, a.answer_id"
    );
    let rows = sqlx::query(sql)
        .bind(user_id)
        .bind(session_id)
        .fetch_all(conn)
        .await?;
    rows.iter().map(answer_from).collect()
}

/// The answer the learner sent with this `op_id`, in any session.
pub async fn answer_by_op(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
) -> Result<Option<AnswerRow>, StoreError> {
    let sql = concat!(answer_select!(), " WHERE a.user_id = $1 AND a.op_id = $2");
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(op_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(answer_from).transpose()
}

/// One answer of the learner by its id.
pub async fn answer_by_id(
    conn: &mut PgConnection,
    user_id: Uuid,
    answer_id: Uuid,
) -> Result<Option<AnswerRow>, StoreError> {
    let sql = concat!(
        answer_select!(),
        " WHERE a.user_id = $1 AND a.answer_id = $2"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(answer_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(answer_from).transpose()
}

/// How many answers the session holds.
pub async fn answer_count(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<i64, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM grammar_answers WHERE user_id = $1 AND session_id = $2",
    )
    .bind(user_id)
    .bind(session_id)
    .fetch_one(conn)
    .await?)
}

/// Whether an answer to this exercise already counts in the session.
pub async fn has_counted(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    exercise_id: Uuid,
) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM grammar_answers a \
         WHERE a.user_id = $1 AND a.session_id = $2 AND a.exercise_id = $3 AND a.counted AND ",
        not_reported!(),
        ")"
    ))
    .bind(user_id)
    .bind(session_id)
    .bind(exercise_id)
    .fetch_one(conn)
    .await?)
}

#[derive(Debug, Clone, Copy)]
pub struct NewAnswer<'a> {
    pub answer_id: Uuid,
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub exercise_id: Uuid,
    pub op_id: Uuid,
    pub value: &'a Value,
    pub correct: Option<bool>,
    pub counted: bool,
    pub error_code: Option<&'a str>,
}

/// Stores an answer. An own sentence (`correct` is `None`) waits for its comment.
pub async fn insert_answer(
    conn: &mut PgConnection,
    answer: &NewAnswer<'_>,
    now: OffsetDateTime,
) -> Result<(), GrammarError> {
    let feedback_state = answer.correct.is_none().then_some("pending");
    sqlx::query(
        "INSERT INTO grammar_answers (answer_id, session_id, user_id, exercise_id, op_id, value, \
         correct, counted, error_code, feedback_state, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(answer.answer_id)
    .bind(answer.session_id)
    .bind(answer.user_id)
    .bind(answer.exercise_id)
    .bind(answer.op_id)
    .bind(Json(answer.value))
    .bind(answer.correct)
    .bind(answer.counted)
    .bind(answer.error_code)
    .bind(feedback_state)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The session was touched: its saved time moves.
pub async fn touch(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_sessions SET updated_at = $3 WHERE user_id = $1 AND session_id = $2",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn set_step(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    step: LessonStep,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_sessions SET step = $3, updated_at = $4 \
         WHERE user_id = $1 AND session_id = $2 AND state = 'open'",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(step.as_str())
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Closes the session with its summary.
pub async fn finish_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    mastery_before: &str,
    summary: &Value,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_sessions SET state = 'finished', finished_at = $3, updated_at = $3, \
         mastery_before = $4, summary = $5 \
         WHERE user_id = $1 AND session_id = $2 AND state = 'open'",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(now)
    .bind(mastery_before)
    .bind(Json(summary))
    .execute(conn)
    .await?;
    Ok(())
}

/// The answers that count in a session, and how many of them are right. Own sentences are not
/// among them.
pub async fn counted_totals(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<(i64, i64), StoreError> {
    let row = sqlx::query(concat!(
        "SELECT count(*) AS answered, count(*) FILTER (WHERE a.correct) AS right \
         FROM grammar_answers a \
         WHERE a.user_id = $1 AND a.session_id = $2 AND a.counted AND a.correct IS NOT NULL AND ",
        not_reported!()
    ))
    .bind(user_id)
    .bind(session_id)
    .fetch_one(conn)
    .await?;
    Ok((row.try_get("answered")?, row.try_get("right")?))
}

/// The score of a game round: the exercises answered, and how many were right at the first try.
pub async fn first_answer_totals(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<(i64, i64), StoreError> {
    let row = sqlx::query(concat!(
        "SELECT count(*) AS answered, count(*) FILTER (WHERE f.correct) AS right FROM (\
         SELECT DISTINCT ON (a.exercise_id) a.correct FROM grammar_answers a \
         WHERE a.user_id = $1 AND a.session_id = $2 AND ",
        not_reported!(),
        " ORDER BY a.exercise_id, a.created_at, a.answer_id) f"
    ))
    .bind(user_id)
    .bind(session_id)
    .fetch_one(conn)
    .await?;
    Ok((row.try_get("answered")?, row.try_get("right")?))
}

/// An own sentence whose comment is not yet written, claimed for a short time.
#[derive(Debug, Clone)]
pub struct Pending {
    pub answer_id: Uuid,
    pub sentence: String,
    pub job_id: Option<Uuid>,
    pub created_at: OffsetDateTime,
}

/// Claims up to `limit` pending answers of the session, newest first, that nobody else holds.
pub async fn claim_pending(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    limit: i64,
    now: OffsetDateTime,
) -> Result<Vec<Pending>, StoreError> {
    let rows = sqlx::query(
        "UPDATE grammar_answers SET feedback_lease_until = $3 \
         WHERE answer_id IN (\
             SELECT answer_id FROM grammar_answers \
             WHERE user_id = $1 AND session_id = $2 AND feedback_state = 'pending' \
             AND (feedback_lease_until IS NULL OR feedback_lease_until < $4) \
             ORDER BY created_at DESC LIMIT $5 FOR UPDATE SKIP LOCKED) \
         RETURNING answer_id, value, feedback_job_id, created_at",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(now + Duration::seconds(LEASE_SECONDS))
    .bind(now)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    let mut claimed: Vec<Pending> = rows
        .iter()
        .map(|row| {
            let value: Json<Value> = row.try_get("value")?;
            Ok(Pending {
                answer_id: row.try_get("answer_id")?,
                sentence: value
                    .0
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(StoreError::Corrupt)?,
                job_id: row.try_get("feedback_job_id")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<Result<_, StoreError>>()?;
    claimed.sort_by_key(|pending| std::cmp::Reverse(pending.created_at));
    Ok(claimed)
}

/// Gives the claim back so the next read tries again.
pub async fn release_claim(
    conn: &mut PgConnection,
    user_id: Uuid,
    answer_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_answers SET feedback_lease_until = NULL \
         WHERE user_id = $1 AND answer_id = $2 AND feedback_state = 'pending'",
    )
    .bind(user_id)
    .bind(answer_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Keeps the id of the job that comments on the answer, and gives the claim back.
pub async fn set_job(
    conn: &mut PgConnection,
    user_id: Uuid,
    answer_id: Uuid,
    job_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_answers SET feedback_job_id = $3, feedback_lease_until = NULL \
         WHERE user_id = $1 AND answer_id = $2 AND feedback_state = 'pending' \
         AND feedback_job_id IS NULL",
    )
    .bind(user_id)
    .bind(answer_id)
    .bind(job_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes the comment, if the answer still waits for it.
pub async fn finish_feedback(
    conn: &mut PgConnection,
    user_id: Uuid,
    answer_id: Uuid,
    feedback: &Value,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_answers SET feedback_state = 'done', feedback = $3, \
         feedback_lease_until = NULL \
         WHERE user_id = $1 AND answer_id = $2 AND feedback_state = 'pending'",
    )
    .bind(user_id)
    .bind(answer_id)
    .bind(Json(feedback))
    .execute(conn)
    .await?;
    Ok(())
}

/// The comment will not come.
pub async fn fail_feedback(
    conn: &mut PgConnection,
    user_id: Uuid,
    answer_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_answers SET feedback_state = 'failed', feedback_lease_until = NULL \
         WHERE user_id = $1 AND answer_id = $2 AND feedback_state = 'pending'",
    )
    .bind(user_id)
    .bind(answer_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Marks the comment of an answer as disagreed with (`true`) or takes it back. Returns whether
/// the learner has such an answer.
pub async fn set_disputed(
    conn: &mut PgConnection,
    user_id: Uuid,
    answer_id: Uuid,
    disputed: bool,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = if disputed {
        sqlx::query(
            "UPDATE grammar_answers SET disputed_at = COALESCE(disputed_at, $3) \
             WHERE user_id = $1 AND answer_id = $2",
        )
        .bind(user_id)
        .bind(answer_id)
        .bind(now)
        .execute(conn)
        .await?
    } else {
        sqlx::query(
            "UPDATE grammar_answers SET disputed_at = NULL WHERE user_id = $1 AND answer_id = $2",
        )
        .bind(user_id)
        .bind(answer_id)
        .execute(conn)
        .await?
    };
    Ok(done.rows_affected() == 1)
}

/// The lesson or review the learner left in the middle, the one touched last. A game is not one.
#[derive(Debug, Clone)]
pub struct Resume {
    pub session_id: Uuid,
    pub topic_code: String,
    pub step: LessonStep,
}

pub async fn resume(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<Resume>, StoreError> {
    let row = sqlx::query(
        "SELECT session_id, topic_code, step FROM grammar_sessions \
         WHERE user_id = $1 AND state = 'open' AND mode IN ('lesson', 'review') \
         ORDER BY updated_at DESC, session_id DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        let step: String = row.try_get("step")?;
        Ok(Resume {
            session_id: row.try_get("session_id")?,
            topic_code: row.try_get("topic_code")?,
            step: LessonStep::parse(&step).ok_or(StoreError::Corrupt)?,
        })
    })
    .transpose()
}
