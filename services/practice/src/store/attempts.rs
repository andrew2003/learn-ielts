//! The attempt row, its lease and its state changes.

use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::snapshot::Skill;
use crate::domain::state::{Event, Facts, InvalidTransition, State, next};

macro_rules! attempt_columns {
    () => {
        "id, user_id, mode, skill, state, resume_state, section_id, version_id, test_id, version, \
         created_at, sound_check_passed_at, audio_ready_at, started_at, audio_ended_at, \
         submitted_at, graded_at, deadline_at, submit_reason, interruption_count, \
         interrupted_total_ms, flags, lease_device_name, lease_claimed_at, lease_last_seen_at, \
         updated_at, interrupted_at, left_at, tab_hidden_since, audio_pos_ms, grade_retry_at, \
         grade_attempts, selection, practice_options, retake_of"
    };
}

const SELECT_OWNED: &str = concat!(
    "SELECT ",
    attempt_columns!(),
    " FROM attempts WHERE id = $1 AND user_id = $2"
);
const SELECT_BY_ID: &str = concat!(
    "SELECT ",
    attempt_columns!(),
    " FROM attempts WHERE id = $1"
);
const SELECT_BY_ID_LOCKED: &str = concat!(
    "SELECT ",
    attempt_columns!(),
    " FROM attempts WHERE id = $1 FOR UPDATE"
);
const SELECT_BY_ID_SKIP_LOCKED: &str = concat!(
    "SELECT ",
    attempt_columns!(),
    " FROM attempts WHERE id = $1 FOR UPDATE SKIP LOCKED"
);
const SELECT_OWNED_LOCKED: &str = concat!(
    "SELECT ",
    attempt_columns!(),
    " FROM attempts WHERE id = $1 AND user_id = $2 FOR UPDATE"
);

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AttemptRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub mode: String,
    pub skill: String,
    pub state: String,
    pub resume_state: Option<String>,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub version: i32,
    pub created_at: OffsetDateTime,
    pub sound_check_passed_at: Option<OffsetDateTime>,
    pub audio_ready_at: Option<OffsetDateTime>,
    pub started_at: Option<OffsetDateTime>,
    pub audio_ended_at: Option<OffsetDateTime>,
    pub submitted_at: Option<OffsetDateTime>,
    pub graded_at: Option<OffsetDateTime>,
    pub deadline_at: Option<OffsetDateTime>,
    pub submit_reason: Option<String>,
    pub interruption_count: i32,
    pub interrupted_total_ms: i64,
    pub flags: Vec<String>,
    pub lease_device_name: String,
    pub lease_claimed_at: OffsetDateTime,
    pub lease_last_seen_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub interrupted_at: Option<OffsetDateTime>,
    pub left_at: Option<OffsetDateTime>,
    pub tab_hidden_since: Option<OffsetDateTime>,
    pub audio_pos_ms: Option<i32>,
    pub grade_retry_at: Option<OffsetDateTime>,
    pub grade_attempts: i32,
    pub selection: Option<Json<Value>>,
    pub practice_options: Option<Json<Value>>,
    pub retake_of: Option<Uuid>,
}

impl AttemptRow {
    /// The stored state. A value the table of states does not know cannot be written, so a
    /// failure here means the row was changed by hand.
    pub fn state(&self) -> State {
        State::parse(&self.state).unwrap_or(State::Created)
    }
}

/// What makes a new attempt a practice attempt.
pub struct NewPractice {
    /// `None` for the whole section.
    pub selection: Option<Value>,
    /// `{reveal, timer_ms?}`.
    pub options: Value,
    pub retake_of: Option<Uuid>,
    pub flags: Vec<String>,
}

pub struct NewAttempt {
    pub id: Uuid,
    pub user_id: Uuid,
    pub skill: Skill,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub lease_hash: Vec<u8>,
    pub device_name: String,
    pub now: OffsetDateTime,
    /// `None`: an exam attempt.
    pub practice: Option<NewPractice>,
}

#[derive(Debug)]
pub enum InsertError {
    /// The user already has an open exam.
    OpenExamExists,
    Db(sqlx::Error),
}

const OPEN_EXAM_INDEX: &str = "attempts_one_open_exam_key";

/// A new attempt with the first lease and its first line of the log: an exam attempt starts in
/// `sound_check`, a practice attempt in `practicing` (already started, no deadline).
pub async fn insert_attempt(
    conn: &mut PgConnection,
    attempt: &NewAttempt,
) -> Result<(), InsertError> {
    let skill = match attempt.skill {
        Skill::Listening => "listening",
        Skill::Reading => "reading",
        Skill::Writing => "writing",
        Skill::Speaking => "speaking",
    };
    let (mode, state, event, started_at, selection, options, retake_of, flags) =
        match &attempt.practice {
            None => (
                "exam",
                "sound_check",
                "create",
                None,
                None,
                None,
                None,
                Vec::new(),
            ),
            Some(practice) => (
                "practice",
                "practicing",
                "practice_started",
                Some(attempt.now),
                practice.selection.as_ref().map(Json),
                Some(Json(&practice.options)),
                practice.retake_of,
                practice.flags.clone(),
            ),
        };
    let inserted = sqlx::query(
        "INSERT INTO attempts (id, user_id, mode, skill, state, section_id, version_id, test_id, \
         created_at, lease_hash, lease_device_name, lease_claimed_at, lease_last_seen_at, \
         updated_at, started_at, selection, practice_options, retake_of, flags) \
         VALUES ($1, $2, $10, $3, $11, $4, $5, $6, $7, $8, $9, $7, $7, $7, $12, $13, $14, $15, $16)",
    )
    .bind(attempt.id)
    .bind(attempt.user_id)
    .bind(skill)
    .bind(attempt.section_id)
    .bind(attempt.version_id)
    .bind(attempt.test_id)
    .bind(attempt.now)
    .bind(&attempt.lease_hash)
    .bind(&attempt.device_name)
    .bind(mode)
    .bind(state)
    .bind(started_at)
    .bind(selection)
    .bind(options)
    .bind(retake_of)
    .bind(flags)
    .execute(&mut *conn)
    .await;
    if let Err(error) = inserted {
        let open_exists = matches!(
            &error,
            sqlx::Error::Database(db) if db.constraint() == Some(OPEN_EXAM_INDEX)
        );
        return Err(if open_exists {
            InsertError::OpenExamExists
        } else {
            InsertError::Db(error)
        });
    }
    sqlx::query(
        "INSERT INTO attempt_transitions (attempt_id, seq, from_state, to_state, event, at) \
         VALUES ($1, 1, 'created', $2, $3, $4)",
    )
    .bind(attempt.id)
    .bind(state)
    .bind(event)
    .bind(attempt.now)
    .execute(&mut *conn)
    .await
    .map_err(InsertError::Db)?;
    Ok(())
}

/// The id of the user's open exam, if any.
pub async fn open_exam(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM attempts WHERE user_id = $1 AND mode = 'exam' \
         AND state NOT IN ('submitted', 'graded', 'expired')",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await
}

/// The exam attempt of the user that is not finished, with what is needed to tell whether its
/// time has run out. Read-only.
#[derive(Debug, sqlx::FromRow)]
pub struct UnfinishedExam {
    pub id: Uuid,
    pub section_id: Uuid,
    pub state: String,
    pub deadline_at: Option<OffsetDateTime>,
    pub lease_last_seen_at: OffsetDateTime,
}

pub async fn unfinished_exam(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<UnfinishedExam>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, section_id, state, deadline_at, lease_last_seen_at FROM attempts \
         WHERE user_id = $1 AND mode = 'exam' \
         AND state IN ('created', 'sound_check', 'listening', 'review_2min', 'interrupted')",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await
}

/// The attempt of `user_id`. One that is someone else's, or does not exist, is `None`.
pub async fn get_owned(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<AttemptRow>, sqlx::Error> {
    sqlx::query_as(SELECT_OWNED)
        .bind(id)
        .bind(user_id)
        .fetch_optional(conn)
        .await
}

/// Like [`get_owned`], and the row is locked until the transaction ends. The hash of the lease
/// token comes with it.
pub async fn lock_owned(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<(AttemptRow, Vec<u8>)>, sqlx::Error> {
    let row: Option<AttemptRow> = sqlx::query_as(SELECT_OWNED_LOCKED)
        .bind(id)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let hash: Vec<u8> = sqlx::query_scalar("SELECT lease_hash FROM attempts WHERE id = $1")
        .bind(id)
        .fetch_one(conn)
        .await?;
    Ok(Some((row, hash)))
}

/// The attempt by id alone. Only for work of the service itself (the sweeper, grading); a
/// request always goes through [`get_owned`] or [`lock_owned`].
pub async fn get_by_id(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<AttemptRow>, sqlx::Error> {
    sqlx::query_as(SELECT_BY_ID)
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// Like [`get_by_id`], and the row is locked until the transaction ends.
pub async fn lock_by_id(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<AttemptRow>, sqlx::Error> {
    sqlx::query_as(SELECT_BY_ID_LOCKED)
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// Like [`lock_by_id`], but a row that someone else holds locked is skipped (`None`): whoever
/// holds it is settling it.
pub async fn try_lock_by_id(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<AttemptRow>, sqlx::Error> {
    sqlx::query_as(SELECT_BY_ID_SKIP_LOCKED)
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// A new holder of the lease. The old token stops working with this statement.
pub async fn set_lease(
    conn: &mut PgConnection,
    id: Uuid,
    lease_hash: &[u8],
    device_name: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE attempts SET lease_hash = $2, lease_device_name = $3, lease_claimed_at = $4, \
         lease_last_seen_at = $4, updated_at = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(lease_hash)
    .bind(device_name)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The holder was heard from.
pub async fn touch_lease(
    conn: &mut PgConnection,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE attempts SET lease_last_seen_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(conn)
        .await?;
    Ok(())
}

/// Raises `version` to `seq` when `seq` is higher.
pub async fn raise_version(
    conn: &mut PgConnection,
    id: Uuid,
    seq: i32,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE attempts SET version = GREATEST(version, $2), updated_at = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(seq)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug)]
pub enum ApplyError {
    NotFound,
    Invalid(InvalidTransition),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for ApplyError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error)
    }
}

#[derive(sqlx::FromRow)]
struct Locked {
    state: String,
    resume_state: Option<String>,
    sound_check_passed_at: Option<OffsetDateTime>,
    audio_ready_at: Option<OffsetDateTime>,
}

macro_rules! update_attempt {
    ($extra:literal) => {
        concat!(
            "UPDATE attempts SET state = $2, updated_at = $3",
            $extra,
            " WHERE id = $1"
        )
    };
}

/// The update of an event: which column it sets. `$3` is the time; `$4` is bound only for the
/// events that use it (`Interrupt`: the state left, `Submit`: the reason).
fn update_sql(event: Event) -> &'static str {
    match event {
        Event::SoundCheckPassed => {
            update_attempt!(", sound_check_passed_at = COALESCE(sound_check_passed_at, $3)")
        }
        Event::AudioReady => update_attempt!(", audio_ready_at = COALESCE(audio_ready_at, $3)"),
        Event::ExamStarted => update_attempt!(", started_at = $3"),
        Event::AudioEnded => update_attempt!(", audio_ended_at = $3"),
        Event::Interrupt => update_attempt!(", resume_state = $4"),
        Event::Resume => update_attempt!(", resume_state = NULL"),
        Event::Submit(_) => update_attempt!(", submitted_at = $3, submit_reason = $4"),
        Event::Expire => update_attempt!(
            ", submitted_at = CASE WHEN started_at IS NULL THEN NULL ELSE $3 END, \
             submit_reason = CASE WHEN started_at IS NULL THEN NULL ELSE 'timeout' END"
        ),
        Event::Grade => update_attempt!(", graded_at = $3"),
    }
}

/// Applies `event` to the attempt inside the caller's transaction: locks the row, checks the
/// table of moves, writes the new state, the time of the event and one line of the log. A move
/// that is not allowed changes nothing.
pub async fn apply_event(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    event: Event,
    now: OffsetDateTime,
) -> Result<State, ApplyError> {
    let locked: Option<Locked> = sqlx::query_as(
        "SELECT state, resume_state, sound_check_passed_at, audio_ready_at FROM attempts \
         WHERE id = $1 FOR UPDATE",
    )
    .bind(attempt_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(locked) = locked else {
        return Err(ApplyError::NotFound);
    };
    let from = State::parse(&locked.state).unwrap_or(State::Created);
    let facts = Facts {
        sound_check_passed: locked.sound_check_passed_at.is_some(),
        audio_ready: locked.audio_ready_at.is_some(),
        resume_state: locked.resume_state.as_deref().and_then(State::parse),
    };
    let to = next(from, event, facts).map_err(ApplyError::Invalid)?;
    let update = sqlx::query(update_sql(event))
        .bind(attempt_id)
        .bind(to.as_str())
        .bind(now);
    let update = match event {
        Event::Interrupt => update.bind(from.as_str()),
        Event::Submit(reason) => update.bind(reason.as_str()),
        _ => update,
    };
    update.execute(&mut *conn).await?;
    sqlx::query(
        "INSERT INTO attempt_transitions (attempt_id, seq, from_state, to_state, event, at) \
         SELECT $1, COALESCE(MAX(seq), 0) + 1, $2, $3, $4, $5 FROM attempt_transitions \
         WHERE attempt_id = $1",
    )
    .bind(attempt_id)
    .bind(from.as_str())
    .bind(to.as_str())
    .bind(event.name())
    .bind(now)
    .execute(conn)
    .await?;
    Ok(to)
}
