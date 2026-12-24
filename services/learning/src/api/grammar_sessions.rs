//! Grammar sessions (F08-R01, R03, R07, R08, R09, R11): start or resume a lesson, a review or a
//! game round of a topic, answer its exercises, get them graded by rule (or an own sentence
//! commented by AI), disagree with that comment, and finish. Every query carries the caller's
//! `user_id`, and the answer keys leave only together with an answer. Exercise texts, typed
//! values, accepted answers, sentences and comments are never logged.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar::is_topic_code;
use super::reply::Reply;
use crate::ai_media::{AiMediaError, FeedbackState, GrammarFeedbackJob};
use crate::app::AppState;
use crate::grammar::mastery::{self, Input, Kind, Round, Standing};
use crate::grammar::pick::{self, Candidate};
use crate::grammar::{ExerciseKind, LessonStep, Mastery, SessionMode, feedback, grade};
use crate::store::grammar::{self, GrammarError, NewResult};
use crate::store::grammar_errors;
use crate::store::grammar_reports as reports;
use crate::store::grammar_sessions::{
    self as store, AnswerRow, NewAnswer, NewSession, OwnSentenceRows, Pending, SessionExercise,
    SessionRow,
};
use crate::vocab::schedule::{day_start, local_date};

/// Exercises of practice a session asks.
const PRACTICE_COUNT: usize = 8;
/// Fewer practice exercises than this and the topic is not ready for a lesson or a review.
const MIN_PRACTICE: usize = 6;
/// Fewer exercises of its kind than this and a topic has no game round.
const MIN_GAME: usize = 4;
/// Answers one session keeps.
const MAX_ANSWERS: i64 = 100;
/// Own sentences whose comment is looked at in one read.
const FEEDBACK_BATCH: i64 = 5;
/// An own sentence still waiting this long has no comment coming.
const FEEDBACK_PATIENCE_SECONDS: i64 = 120;
/// What `ai-media` accepts of the task text.
const MAX_TASK_CHARS: usize = 300;

/// The time of the clock, cut to what the database keeps.
pub(super) fn now_of(state: &AppState) -> OffsetDateTime {
    let now = state.clock.now();
    let micros = now.nanosecond() / 1000 * 1000;
    now.replace_nanosecond(micros).unwrap_or(now)
}

pub(super) fn internal() -> ApiError {
    ApiError::from(Problem::internal())
}

fn grammar_error(error: GrammarError) -> ApiError {
    match error {
        GrammarError::Store(error) => store_error(error),
        other => {
            tracing::error!(error = %other, "grammar store error");
            internal()
        }
    }
}

fn corrupt(what: &str) -> ApiError {
    tracing::error!(
        what,
        "a stored grammar value does not have the expected shape"
    );
    internal()
}

fn finished_error() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "SESSION_FINISHED", "Session finished")
        .with_detail("The session is finished; start a new one.")
}

fn not_enough() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "NOT_ENOUGH_EXERCISES",
        "Not enough exercises",
    )
    .with_detail("This topic has too few exercises for a session yet.")
}

fn rfc3339(at: OffsetDateTime) -> ApiResult<String> {
    at.to_offset(UtcOffset::UTC)
        .format(&Rfc3339)
        .map_err(|_| internal())
}

// ---------------------------------------------------------------------------------------------
// What a session looks like to the learner.

fn localized(value: &Value, what: &str) -> ApiResult<Value> {
    let vi = value.get("vi").and_then(Value::as_str);
    let en = value.get("en").and_then(Value::as_str);
    match (vi, en) {
        (Some(vi), Some(en)) => Ok(json!({"vi": vi, "en": en})),
        _ => Err(corrupt(what)),
    }
}

fn texts_of(content: &Value, key: &str) -> ApiResult<Vec<String>> {
    match content.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| corrupt("exercise list"))
            })
            .collect(),
        Some(_) => Err(corrupt("exercise list")),
    }
}

/// An exercise as the contract shows it before an answer: built from an allow-list, so no key
/// (`accepted`, `distractors`, `explanation`, `error_code`, the hash) can reach the screen.
pub(super) fn exercise_json(session_id: Uuid, exercise: &SessionExercise) -> ApiResult<Value> {
    let content = &exercise.content;
    let seed = pick::seed(session_id, exercise.exercise_id);
    let options = if exercise.kind == ExerciseKind::ChooseAnswer {
        pick::shuffled(&seed, &texts_of(content, "options")?)
    } else {
        Vec::new()
    };
    let pieces = if exercise.kind == ExerciseKind::Reorder {
        pick::shuffled_pieces(&seed, &texts_of(content, "pieces")?, &exercise.order_keys)
    } else {
        Vec::new()
    };
    let text = match content.get("text") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(text)) => json!(text),
        Some(_) => return Err(corrupt("exercise text")),
    };
    let instruction = content
        .get("instruction")
        .ok_or_else(|| corrupt("exercise instruction"))?;
    Ok(json!({
        "exercise_id": exercise.exercise_id,
        "kind": exercise.kind.as_str(),
        "instruction": localized(instruction, "exercise instruction")?,
        "text": text,
        "options": options,
        "pieces": pieces,
        "origin": exercise.origin.as_str(),
    }))
}

fn feedback_json(state: Option<&str>, stored: Option<&Value>) -> Value {
    let kept = stored.filter(|_| state == Some("done"));
    let needs_check = kept
        .and_then(|value| value.get("needs_check"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let issues = kept
        .and_then(|value| value.get("issues"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    json!({
        "state": state.unwrap_or("failed"),
        "needs_check": needs_check,
        "issues": issues,
        "ai": true,
    })
}

fn answer_json(row: &AnswerRow) -> Value {
    let explanation = localized(&row.explanation, "answer explanation").unwrap_or(Value::Null);
    if row.correct.is_some() {
        json!({
            "answer_id": row.answer_id,
            "exercise_id": row.exercise_id,
            "value": row.value,
            "correct": row.correct,
            "accepted": row.accepted,
            "explanation": explanation,
            "error_code": row.error_code,
            "feedback": null,
            "disputed": row.disputed,
        })
    } else {
        json!({
            "answer_id": row.answer_id,
            "exercise_id": row.exercise_id,
            "value": row.value,
            "correct": null,
            "accepted": [],
            "explanation": null,
            "error_code": null,
            "feedback": feedback_json(row.feedback_state.as_deref(), row.feedback.as_ref()),
            "disputed": row.disputed,
        })
    }
}

fn answer_reply(row: &AnswerRow) -> Reply {
    let status = if row.correct.is_some() {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Reply::json(status, answer_json(row))
}

async fn session_json(
    conn: &mut PgConnection,
    user_id: Uuid,
    row: &SessionRow,
) -> ApiResult<Value> {
    let exercises = store::session_exercises(conn, user_id, row.session_id)
        .await
        .map_err(store_error)?;
    let answers = store::answers(conn, user_id, row.session_id)
        .await
        .map_err(store_error)?;
    let exercises = exercises
        .iter()
        .map(|exercise| exercise_json(row.session_id, exercise))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(json!({
        "session_id": row.session_id,
        "topic_code": row.topic_code,
        "mode": row.mode.as_str(),
        "lesson_version": row.lesson_version,
        "step": row.step.as_str(),
        "state": if row.finished { "finished" } else { "open" },
        "exercises": exercises,
        "answers": answers.iter().map(answer_json).collect::<Vec<_>>(),
        "summary": row.summary.clone().unwrap_or(Value::Null),
    }))
}

// ---------------------------------------------------------------------------------------------
// Start.

fn start_request(bytes: &[u8]) -> ApiResult<(String, SessionMode)> {
    let map = parse_object(bytes, &["topic_code", "mode"])?;
    let mut reader = FieldReader::new();
    let topic = reader.string(&map, "topic_code").and_then(|code| {
        if is_topic_code(code) {
            Some(code.to_owned())
        } else {
            reader.invalid("topic_code");
            None
        }
    });
    let mode = reader.string(&map, "mode").and_then(|name| {
        let mode = SessionMode::parse(name);
        if mode.is_none() {
            reader.invalid("mode");
        }
        mode
    });
    reader.finish()?;
    match (topic, mode) {
        (Some(topic), Some(mode)) => Ok((topic, mode)),
        _ => Err(internal()),
    }
}

/// Opens the session, or finds the one that is open. `None`: another start won the race, read it.
async fn try_open(
    state: &AppState,
    user_id: Uuid,
    topic_code: &str,
    mode: SessionMode,
) -> ApiResult<Option<Reply>> {
    let now = now_of(state);
    let mut tx = state.pool.begin().await?;
    store::lock_topic(&mut tx, user_id, topic_code)
        .await
        .map_err(store_error)?;
    let lesson = grammar::published_lesson(&mut tx, topic_code)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if let Some(open) = store::open_session(&mut tx, user_id, topic_code, mode)
        .await
        .map_err(store_error)?
    {
        let body = session_json(&mut tx, user_id, &open).await?;
        return Ok(Some(Reply::json(StatusCode::OK, body)));
    }
    if mode == SessionMode::Review
        && grammar::mastery(&mut tx, user_id, topic_code)
            .await
            .map_err(store_error)?
            .is_none()
    {
        return Err(ApiError::not_found());
    }
    let game = mode.game_kind();
    let pool = grammar::practice_pool(&mut tx, user_id, topic_code, game)
        .await
        .map_err(store_error)?;
    if pool.len() < game.map_or(MIN_PRACTICE, |_| MIN_GAME) {
        return Err(not_enough());
    }
    let session_id = state.ids.next_id();
    let candidates: Vec<Candidate> = pool
        .iter()
        .map(|entry| Candidate {
            exercise_id: entry.exercise_id,
            kind: entry.kind,
            last_answered: entry.last_answered,
        })
        .collect();
    let mut exercise_ids: Vec<Uuid> = pick::pick(session_id, &candidates, PRACTICE_COUNT)
        .iter()
        .map(|candidate| candidate.exercise_id)
        .collect();
    if mode == SessionMode::Lesson {
        let topic = grammar::topic(&mut tx, topic_code)
            .await
            .map_err(store_error)?
            .ok_or_else(ApiError::not_found)?;
        let error_code = topic
            .error_codes
            .first()
            .ok_or_else(|| corrupt("topic error codes"))?;
        let instruction = lesson
            .content
            .get("use_task")
            .ok_or_else(|| corrupt("lesson use task"))?;
        let own = store::ensure_own_sentence_rows(
            &mut tx,
            &OwnSentenceRows {
                topic_code,
                version: lesson.version,
                origin: lesson.origin,
                error_code,
                instruction,
                ids: [state.ids.next_id(), state.ids.next_id()],
            },
            now,
        )
        .await
        .map_err(grammar_error)?;
        if own.len() != 2 {
            return Err(corrupt("own sentence rows"));
        }
        exercise_ids.extend(
            reports::askable(&mut tx, user_id, &own)
                .await
                .map_err(store_error)?,
        );
    }
    let created = NewSession {
        session_id,
        user_id,
        topic_code,
        mode,
        lesson_version: lesson.version,
        step: mode.first_step(),
    };
    match store::insert_session(&mut tx, &created, &exercise_ids, now).await {
        Ok(()) => {}
        Err(GrammarError::Rejected) => return Ok(None),
        Err(error) => return Err(grammar_error(error)),
    }
    let row = store::session(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(internal)?;
    let body = session_json(&mut tx, user_id, &row).await?;
    tx.commit().await?;
    tracing::info!(session_id = %session_id, exercises = exercise_ids.len(), "grammar session started");
    Ok(Some(Reply::json(StatusCode::CREATED, body)))
}

async fn open(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let (topic_code, mode) = start_request(bytes)?;
    for _ in 0..2 {
        if let Some(reply) = try_open(state, user_id, &topic_code, mode).await? {
            return Ok(reply);
        }
    }
    Err(internal())
}

/// `POST /api/v1/grammar/sessions`.
pub async fn start(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || async { open(&state, user_id, &bytes).await };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Read, with the comments that are still on their way.

/// What a feedback job needs to know about the topic of a session.
struct JobBase {
    topic_code: String,
    error_codes: Vec<String>,
    task_en: String,
}

async fn job_base(
    conn: &mut PgConnection,
    session: &SessionRow,
) -> Result<Option<JobBase>, crate::store::StoreError> {
    let Some(topic) = grammar::topic(conn, &session.topic_code).await? else {
        return Ok(None);
    };
    let Some(lesson) =
        grammar::lesson_version(conn, &session.topic_code, session.lesson_version).await?
    else {
        return Ok(None);
    };
    let task: String = lesson
        .content
        .get("use_task")
        .and_then(|task| task.get("en"))
        .and_then(Value::as_str)
        .map(|task| task.trim().chars().take(MAX_TASK_CHARS).collect())
        .unwrap_or_default();
    if task.is_empty() {
        return Ok(None);
    }
    Ok(Some(JobBase {
        topic_code: session.topic_code.clone(),
        error_codes: topic.error_codes,
        task_en: task,
    }))
}

/// What becomes of one pending comment after `ai-media` was asked.
enum Outcome {
    /// Still waiting: the claim is given back for the next read (or the answer fails when it
    /// has waited too long).
    Waiting,
    Failed,
    Done(Value),
}

/// Moves one pending comment on: makes the job, reads it, stores what came of it. No database
/// connection is held while `ai-media` is asked. A failure to reach `ai-media` leaves the answer
/// pending for the next read; only an answer that is still waiting after
/// [`FEEDBACK_PATIENCE_SECONDS`] is given up, so a result that is ready is always taken.
async fn settle(
    state: &AppState,
    user_id: Uuid,
    base: Option<&JobBase>,
    pending: &Pending,
    now: OffsetDateTime,
    only_create: bool,
) -> ApiResult<()> {
    let job_id = match pending.job_id {
        Some(job_id) => Some(job_id),
        None => match base {
            None => {
                return store_outcome(state, user_id, pending, now, Outcome::Failed).await;
            }
            Some(base) => {
                let job = GrammarFeedbackJob {
                    user_id,
                    answer_id: pending.answer_id,
                    topic_code: base.topic_code.clone(),
                    error_codes: base.error_codes.clone(),
                    task_en: base.task_en.clone(),
                    sentence: pending.sentence.clone(),
                };
                match state.ai_media.create_grammar_feedback(&job).await {
                    Ok(job_id) => {
                        let mut conn = state.pool.acquire().await?;
                        store::set_job(&mut conn, user_id, pending.answer_id, job_id)
                            .await
                            .map_err(store_error)?;
                        if only_create {
                            return Ok(());
                        }
                        Some(job_id)
                    }
                    Err(AiMediaError::Unavailable | AiMediaError::QuotaExceeded { .. }) => None,
                }
            }
        },
    };
    let outcome = match job_id {
        None => Outcome::Waiting,
        Some(job_id) => match state.ai_media.grammar_feedback_result(job_id).await {
            Ok(FeedbackState::Pending) | Err(_) => Outcome::Waiting,
            Ok(FeedbackState::Failed | FeedbackState::Done(None)) => Outcome::Failed,
            Ok(FeedbackState::Done(Some(output))) => {
                Outcome::Done(feedback::check(&pending.sentence, &output).to_json())
            }
        },
    };
    store_outcome(state, user_id, pending, now, outcome).await
}

/// Writes what came of one pending comment, on a connection taken only for this write.
async fn store_outcome(
    state: &AppState,
    user_id: Uuid,
    pending: &Pending,
    now: OffsetDateTime,
    outcome: Outcome,
) -> ApiResult<()> {
    let waited_too_long = now - pending.created_at > Duration::seconds(FEEDBACK_PATIENCE_SECONDS);
    let mut conn = state.pool.acquire().await?;
    let stored = match outcome {
        Outcome::Waiting if waited_too_long => {
            store::fail_feedback(&mut conn, user_id, pending.answer_id).await
        }
        Outcome::Waiting => store::release_claim(&mut conn, user_id, pending.answer_id).await,
        Outcome::Failed => store::fail_feedback(&mut conn, user_id, pending.answer_id).await,
        Outcome::Done(checked) => {
            store::finish_feedback(&mut conn, user_id, pending.answer_id, &checked).await
        }
    };
    stored.map_err(store_error)
}

/// Looks at the comments of the session that are still pending (at most a few per call).
async fn reconcile(
    state: &AppState,
    user_id: Uuid,
    session: &SessionRow,
    only_create: bool,
) -> ApiResult<()> {
    let now = now_of(state);
    let (claimed, base) = {
        let mut conn = state.pool.acquire().await?;
        let claimed =
            store::claim_pending(&mut conn, user_id, session.session_id, FEEDBACK_BATCH, now)
                .await
                .map_err(store_error)?;
        let base = if claimed.is_empty() {
            None
        } else {
            job_base(&mut conn, session).await.map_err(store_error)?
        };
        (claimed, base)
    };
    for pending in &claimed {
        settle(state, user_id, base.as_ref(), pending, now, only_create).await?;
    }
    Ok(())
}

/// `GET /api/v1/grammar/sessions/{session_id}`.
pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(session_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let session_id = parse_id(&session_id)?;
    let mut conn = state.pool.acquire().await?;
    let found = store::session(&mut conn, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    drop(conn);
    reconcile(&state, user_id, &found, false).await?;
    let mut conn = state.pool.acquire().await?;
    let body = session_json(&mut conn, user_id, &found).await?;
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

// ---------------------------------------------------------------------------------------------
// Step and finish.

struct Change {
    step: Option<LessonStep>,
    finish: bool,
}

fn update_request(bytes: &[u8]) -> ApiResult<Change> {
    let map = parse_object(bytes, &["step", "finished"])?;
    if map.is_empty() {
        return Err(refused("body", "EMPTY"));
    }
    let mut reader = FieldReader::new();
    let step = map.get("step").and_then(|value| {
        let step = value.as_str().and_then(LessonStep::parse);
        if step.is_none() {
            reader.invalid("step");
        }
        step
    });
    let finish = map.get("finished").is_some_and(|value| {
        let finish = value.as_bool() == Some(true);
        if !finish {
            reader.invalid("finished");
        }
        finish
    });
    reader.finish()?;
    Ok(Change { step, finish })
}

/// Whether the learner made an error code of the topic often enough since the level last
/// changed, inside the last study days.
async fn repeated_since(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic: &str,
    tz: &str,
    level_changed_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<bool, crate::store::StoreError> {
    let Some(row) = grammar::topic(conn, topic).await? else {
        return Ok(false);
    };
    let window = grammar_errors::window_start(conn, tz, now, grammar_errors::REPEAT_DAYS).await?;
    let counts =
        grammar_errors::counts_between(conn, user_id, window.max(level_changed_at), now).await?;
    Ok(grammar_errors::repeated(&counts)
        .iter()
        .any(|found| row.error_codes.contains(&found.code)))
}

pub(super) fn level_text(level: Option<Mastery>) -> &'static str {
    level.map_or("not_started", Mastery::as_str)
}

pub(super) fn summary_json(
    (answered, correct): (i64, i64),
    before: &str,
    after: Option<Mastery>,
    next_review_at: Option<OffsetDateTime>,
) -> ApiResult<Value> {
    Ok(json!({
        "answered": answered,
        "correct": correct,
        "mastery_before": before,
        "mastery_after": level_text(after),
        "next_review_at": match next_review_at {
            Some(at) => Value::String(rfc3339(at)?),
            None => Value::Null,
        },
    }))
}

/// A game is only scored: the topic stays where it is.
async fn finish_game(
    conn: &mut PgConnection,
    user_id: Uuid,
    session: &SessionRow,
    now: OffsetDateTime,
) -> ApiResult<()> {
    let totals = store::first_answer_totals(conn, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    let current = grammar::mastery(conn, user_id, &session.topic_code)
        .await
        .map_err(store_error)?;
    let level = current.as_ref().map(|row| row.level);
    let next_review_at = current.as_ref().and_then(|row| row.next_review_at);
    let before = level_text(level);
    let summary = summary_json(totals, before, level, next_review_at)?;
    store::finish_session(conn, user_id, session.session_id, before, &summary, now)
        .await
        .map_err(store_error)
}

/// What finishing does to the topic, and the session's summary. One transaction with the
/// caller's: the session row is already locked.
async fn finish_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    session: &SessionRow,
    tz: &str,
    now: OffsetDateTime,
) -> ApiResult<()> {
    let kind = match session.mode {
        SessionMode::Lesson => Kind::Lesson,
        SessionMode::Review => Kind::Review,
        SessionMode::GameFixError | SessionMode::GameReorder => {
            return finish_game(conn, user_id, session, now).await;
        }
    };
    let topic = session.topic_code.as_str();
    store::lock_topic(conn, user_id, topic)
        .await
        .map_err(store_error)?;
    let totals = store::counted_totals(conn, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    let result = RoundResult {
        topic,
        session_id: session.session_id,
        kind,
        answered: totals.0,
        correct: totals.1,
    };
    let standing = apply_rules(conn, user_id, &result, tz, now).await?;
    let before = standing.before;
    let summary = summary_json(totals, before, standing.after, standing.next_review_at)?;
    store::finish_session(conn, user_id, session.session_id, before, &summary, now)
        .await
        .map_err(store_error)
}

/// What a lesson or a review came to.
pub(super) struct RoundResult<'a> {
    pub topic: &'a str,
    pub session_id: Uuid,
    pub kind: Kind,
    pub answered: i64,
    pub correct: i64,
}

/// The learner's standing around a result.
pub(super) struct Moved {
    /// `not_started` when there was none.
    pub before: &'static str,
    pub after: Option<Mastery>,
    pub next_review_at: Option<OffsetDateTime>,
}

/// Records the result of a lesson or a review finished at `now` and moves the standing on the
/// topic by it. The caller holds the lock on the topic.
pub(super) async fn apply_rules(
    conn: &mut PgConnection,
    user_id: Uuid,
    result: &RoundResult<'_>,
    tz: &str,
    now: OffsetDateTime,
) -> ApiResult<Moved> {
    let RoundResult {
        topic,
        session_id,
        kind,
        answered,
        correct,
    } = *result;
    let current = grammar::mastery(conn, user_id, topic)
        .await
        .map_err(store_error)?;
    let today = local_date(now);
    let mut recent: Vec<Round> = Vec::new();
    if mastery::records_result(kind, answered) {
        let earlier = grammar::recent_results(conn, user_id, topic, 1)
            .await
            .map_err(store_error)?;
        let result = NewResult {
            result_id: session_id,
            topic_code: topic,
            study_day: today,
            answered: i16::try_from(answered).map_err(|_| internal())?,
            correct: i16::try_from(correct).map_err(|_| internal())?,
        };
        grammar::record_review_result(conn, user_id, &result, now)
            .await
            .map_err(grammar_error)?;
        recent.push(Round {
            study_day: today,
            answered,
            correct,
        });
        recent.extend(earlier.iter().map(|result| Round {
            study_day: result.study_day,
            answered: i64::from(result.answered),
            correct: i64::from(result.correct),
        }));
    }
    let standing = current.as_ref().map(|row| Standing {
        level: row.level,
        stage: row.review_stage,
        next_review_at: row.next_review_at,
    });
    let put = mastery::plan(&Input {
        kind,
        answered,
        correct,
        current: standing,
        recent: &recent,
        today,
        now,
        day_start,
    });
    let (mut after, mut next_review_at) = match put {
        Some(put) => {
            let row = grammar::put_mastery(
                conn,
                user_id,
                &grammar::PutMastery {
                    topic_code: topic,
                    level: put.level,
                    review_stage: put.stage,
                    next_review_at: put.next_review_at,
                },
                now,
            )
            .await
            .map_err(grammar_error)?;
            (Some(row.level), row.next_review_at)
        }
        None => (
            current.as_ref().map(|row| row.level),
            current.as_ref().and_then(|row| row.next_review_at),
        ),
    };
    if after == Some(Mastery::GoodAtExercises) {
        let standing = grammar::mastery(conn, user_id, topic)
            .await
            .map_err(store_error)?;
        if let Some(row) = standing {
            let repeated = repeated_since(conn, user_id, topic, tz, row.level_changed_at, now)
                .await
                .map_err(store_error)?;
            let back =
                mastery::step_back(row.level, repeated, today, row.next_review_at, day_start);
            if let Some(back) = back {
                let row = grammar::put_mastery(
                    conn,
                    user_id,
                    &grammar::PutMastery {
                        topic_code: topic,
                        level: back.level,
                        review_stage: back.stage,
                        next_review_at: back.next_review_at,
                    },
                    now,
                )
                .await
                .map_err(grammar_error)?;
                after = Some(row.level);
                next_review_at = row.next_review_at;
            }
        }
    }
    Ok(Moved {
        before: level_text(current.as_ref().map(|row| row.level)),
        after,
        next_review_at,
    })
}

async fn update(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let change = update_request(bytes)?;
    let now = now_of(state);
    // The zone is asked before the transaction: no call to another service holds a row.
    let tz = if change.finish {
        crate::identity::profile::for_user(state, user_id, now)
            .await
            .tz
    } else {
        String::new()
    };
    let mut tx = state.pool.begin().await?;
    let session = store::lock_session(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if session.finished {
        return Err(finished_error());
    }
    let mut step = session.step;
    if let Some(to) = change.step {
        if !session.mode.can_move(session.step, to) {
            return Err(refused("step", "INVALID_STEP"));
        }
        if to != session.step {
            store::set_step(&mut tx, user_id, session_id, to, now)
                .await
                .map_err(store_error)?;
            step = to;
        }
    }
    if change.finish {
        if session.mode.game_kind().is_none() && step != LessonStep::WrapUp {
            return Err(refused("finished", "STEP_NOT_REACHED"));
        }
        finish_session(&mut tx, user_id, &session, &tz, now).await?;
    }
    let row = store::session(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(internal)?;
    let body = session_json(&mut tx, user_id, &row).await?;
    tx.commit().await?;
    if change.finish {
        tracing::info!(session_id = %session_id, "grammar session finished");
    }
    Ok(Reply::json(StatusCode::OK, body))
}

/// `PATCH /api/v1/grammar/sessions/{session_id}`.
pub async fn patch(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(session_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let session_id = parse_id(&session_id)?;
    let bytes = read_body(body).await?;
    let action = || async { update(&state, user_id, session_id, &bytes).await };
    write(
        &state,
        user_id,
        "PATCH",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Answers.

struct Given {
    op_id: Uuid,
    exercise_id: Uuid,
    value: Value,
}

fn given(bytes: &[u8]) -> ApiResult<Given> {
    let map = parse_object(bytes, &["op_id", "exercise_id", "value"])?;
    let mut reader = FieldReader::new();
    let mut id_of = |field: &str| {
        let id = reader.string(&map, field).map(Uuid::parse_str)?;
        if id.is_err() {
            reader.invalid(field);
        }
        id.ok()
    };
    let op_id = id_of("op_id");
    let exercise_id = id_of("exercise_id");
    let value = match map.get("value") {
        None => {
            reader.extend(vec![FieldError::new("value", "REQUIRED")]);
            None
        }
        Some(value @ (Value::String(_) | Value::Array(_))) => Some(value.clone()),
        Some(_) => {
            reader.invalid("value");
            None
        }
    };
    reader.finish()?;
    match (op_id, exercise_id, value) {
        (Some(op_id), Some(exercise_id), Some(value)) => Ok(Given {
            op_id,
            exercise_id,
            value,
        }),
        _ => Err(internal()),
    }
}

async fn record(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    given: Given,
) -> ApiResult<Reply> {
    let now = now_of(state);
    let mut tx = state.pool.begin().await?;
    let session = store::lock_session(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if let Some(stored) = store::answer_by_op(&mut tx, user_id, given.op_id)
        .await
        .map_err(store_error)?
    {
        if stored.session_id == session_id {
            return Ok(answer_reply(&stored));
        }
        return Err(refused("op_id", "INVALID"));
    }
    if session.finished {
        return Err(finished_error());
    }
    let exercise = store::keyed_exercise(&mut tx, user_id, session_id, given.exercise_id)
        .await
        .map_err(store_error)?
        .ok_or_else(|| refused("exercise_id", "NOT_IN_SESSION"))?;
    let count = store::answer_count(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?;
    if count >= MAX_ANSWERS {
        return Err(refused("op_id", "TOO_MANY"));
    }
    let value = grade::read_value(exercise.kind, &given.value)
        .map_err(|error| refused("value", error.code()))?;
    let answer_id = state.ids.next_id();
    let (stored_value, correct, counted, error_code) = match &value {
        grade::Given::Text(text) if exercise.kind == ExerciseKind::OwnSentence => {
            (json!(text), None, false, None)
        }
        graded => {
            let correct = grade::is_correct(graded, &exercise.pieces, &exercise.accepted);
            // A game answer never counts: no error, review or mastery comes from it.
            let counts = session.mode.game_kind().is_none()
                && !store::has_counted(&mut tx, user_id, session_id, exercise.exercise_id)
                    .await
                    .map_err(store_error)?
                && !reports::is_reported(&mut tx, user_id, exercise.exercise_id)
                    .await
                    .map_err(store_error)?;
            (
                given.value.clone(),
                Some(correct),
                counts,
                Some(exercise.error_code.as_str()),
            )
        }
    };
    let answer = NewAnswer {
        answer_id,
        session_id,
        user_id,
        exercise_id: exercise.exercise_id,
        op_id: given.op_id,
        value: &stored_value,
        correct,
        counted,
        error_code,
    };
    match store::insert_answer(&mut tx, &answer, now).await {
        Ok(()) => {}
        Err(GrammarError::Rejected) => return Err(refused("op_id", "INVALID")),
        Err(error) => return Err(grammar_error(error)),
    }
    store::touch(&mut tx, user_id, session_id, now)
        .await
        .map_err(store_error)?;
    let row = store::answer_by_id(&mut tx, user_id, answer_id)
        .await
        .map_err(store_error)?
        .ok_or_else(internal)?;
    tx.commit().await?;
    if correct.is_none()
        && let Err(error) = reconcile(state, user_id, &session, true).await
    {
        tracing::warn!(session_id = %session_id, status = error.status(), "own sentence comment not started");
    }
    Ok(answer_reply(&row))
}

/// `POST /api/v1/grammar/sessions/{session_id}/answers`.
pub async fn answer(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(session_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let session_id = parse_id(&session_id)?;
    let bytes = read_body(body).await?;
    let action = || async { record(&state, user_id, session_id, given(&bytes)?).await };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Disagreeing with a comment.

async fn mark_disputed(
    state: &AppState,
    user_id: Uuid,
    answer_id: Uuid,
    disputed: bool,
) -> ApiResult<Reply> {
    let now = now_of(state);
    let mut tx = state.pool.begin().await?;
    let found = store::answer_by_id(&mut tx, user_id, answer_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if disputed && found.feedback_state.as_deref() != Some("done") {
        return Err(
            ApiError::new(StatusCode::CONFLICT, "NO_FEEDBACK", "No feedback")
                .with_detail("This answer has no AI feedback to disagree with."),
        );
    }
    store::set_disputed(&mut tx, user_id, answer_id, disputed, now)
        .await
        .map_err(store_error)?;
    tx.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT))
}

async fn dispute_call(
    state: Arc<AppState>,
    user_id: Uuid,
    headers: HeaderMap,
    uri: Uri,
    answer_id: String,
    method: &'static str,
    disputed: bool,
) -> ApiResult<Response> {
    let answer_id = parse_id(&answer_id)?;
    let bytes = Bytes::new();
    let action = || async { mark_disputed(&state, user_id, answer_id, disputed).await };
    write(
        &state,
        user_id,
        method,
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

/// `POST /api/v1/grammar/answers/{answer_id}/dispute`.
pub async fn dispute(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(answer_id): Path<String>,
) -> ApiResult<Response> {
    dispute_call(state, caller.user_id, headers, uri, answer_id, "POST", true).await
}

/// `DELETE /api/v1/grammar/answers/{answer_id}/dispute`.
pub async fn withdraw(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(answer_id): Path<String>,
) -> ApiResult<Response> {
    dispute_call(
        state,
        caller.user_id,
        headers,
        uri,
        answer_id,
        "DELETE",
        false,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_r01_a_start_request_is_a_closed_object() {
        assert!(start_request(br#"{"topic_code":"GR-2-04","mode":"lesson"}"#).is_ok());
        for bad in [
            r#"{"topic_code":"GR-2-04","mode":"game_puzzle"}"#,
            r#"{"topic_code":"GR-9-04","mode":"lesson"}"#,
            r#"{"topic_code":"GR-2-04"}"#,
            r#"{"topic_code":"GR-2-04","mode":"lesson","user_id":"x"}"#,
        ] {
            assert_eq!(
                start_request(bad.as_bytes()).err().map(|e| e.status()),
                Some(422),
                "{bad}"
            );
        }
    }

    #[test]
    fn f08_r01_an_update_names_a_step_or_finished() {
        assert!(update_request(br#"{"step":"use"}"#).is_ok());
        assert!(update_request(br#"{"finished":true}"#).is_ok());
        for bad in [
            "{}",
            r#"{"step":"jump"}"#,
            r#"{"finished":false}"#,
            r#"{"finished":"yes"}"#,
            r#"{"other":1}"#,
        ] {
            assert_eq!(
                update_request(bad.as_bytes()).err().map(|e| e.status()),
                Some(422),
                "{bad}"
            );
        }
    }
}
