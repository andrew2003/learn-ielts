//! The study session of a learner for one local day and its items. Every query carries
//! `user_id`. Reasons, topics and positions are never logged.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use crate::counted_sql;
use crate::planner::{Kind, Reason};

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub session_id: Uuid,
    pub study_date: Date,
    pub tz: String,
    pub minutes_planned: i32,
    pub light: bool,
    pub version: i32,
    pub state: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Pending,
    InProgress,
    Paused,
    Done,
    Removed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Removed => "removed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "paused" => Some(Self::Paused),
            "done" => Some(Self::Done),
            "removed" => Some(Self::Removed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Rules,
    User,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rules => "rules",
            Self::User => "user",
        }
    }
}

/// Where a paused item continues. Each part is short text, a number or an id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Position {
    pub step: Option<String>,
    pub index: Option<i64>,
    pub ref_id: Option<Uuid>,
}

impl Position {
    pub fn to_json(&self) -> Value {
        serde_json::json!({"step": self.step, "index": self.index, "ref_id": self.ref_id})
    }

    fn from_json(value: &Value) -> Self {
        Self {
            step: value.get("step").and_then(Value::as_str).map(str::to_owned),
            index: value.get("index").and_then(Value::as_i64),
            ref_id: value
                .get("ref_id")
                .and_then(Value::as_str)
                .and_then(|text| Uuid::parse_str(text).ok()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ItemRow {
    pub item_id: Uuid,
    pub ord: i32,
    pub kind: Kind,
    pub topic_code: Option<String>,
    pub section_id: Option<Uuid>,
    pub pattern_id: Option<Uuid>,
    pub error_code: Option<String>,
    pub minutes: i32,
    pub reason: Reason,
    pub state: State,
    pub position: Option<Position>,
    pub origin: Origin,
    pub deferred_to: Option<Date>,
}

macro_rules! session_columns {
    () => {
        "session_id, study_date, tz, minutes_planned, light, version, state"
    };
}

fn session_from(row: &PgRow) -> Result<SessionRow, StoreError> {
    Ok(SessionRow {
        session_id: row.try_get("session_id")?,
        study_date: row.try_get("study_date")?,
        tz: row.try_get("tz")?,
        minutes_planned: row.try_get("minutes_planned")?,
        light: row.try_get("light")?,
        version: row.try_get("version")?,
        state: row.try_get("state")?,
    })
}

pub async fn session_for_day(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM daily_sessions WHERE user_id = $1 AND study_date = $2"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(day)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

pub async fn session_by_id(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM daily_sessions WHERE user_id = $1 AND session_id = $2"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(session_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

/// The same row, and nobody else can change it until the transaction ends.
pub async fn lock_day(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM daily_sessions WHERE user_id = $1 AND study_date = $2 FOR UPDATE"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(day)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

pub async fn lock_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<SessionRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        session_columns!(),
        " FROM daily_sessions WHERE user_id = $1 AND session_id = $2 FOR UPDATE"
    );
    let row = sqlx::query(sql)
        .bind(user_id)
        .bind(session_id)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(session_from).transpose()
}

/// The session an item belongs to, when the item is the learner's.
pub async fn session_of_item(
    conn: &mut PgConnection,
    user_id: Uuid,
    item_id: Uuid,
) -> Result<Option<Uuid>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT session_id FROM daily_session_items WHERE user_id = $1 AND item_id = $2",
    )
    .bind(user_id)
    .bind(item_id)
    .fetch_optional(conn)
    .await?)
}

/// The version of the learner's newest session.
pub async fn newest_version(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<i32>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT version FROM daily_sessions WHERE user_id = $1 \
         ORDER BY study_date DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?)
}

pub struct NewSession<'a> {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub study_date: Date,
    pub tz: &'a str,
    pub light: bool,
}

/// Makes the session of the day. `false` when another call made it first.
pub async fn insert_session(
    conn: &mut PgConnection,
    new: &NewSession<'_>,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO daily_sessions (session_id, user_id, study_date, tz, minutes_planned, \
         light, version, state, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, 0, $5, 1, 'planned', $6, $6) \
         ON CONFLICT (user_id, study_date) DO NOTHING",
    )
    .bind(new.session_id)
    .bind(new.user_id)
    .bind(new.study_date)
    .bind(new.tz)
    .bind(new.light)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

fn item_from(row: &PgRow) -> Result<ItemRow, StoreError> {
    let kind: String = row.try_get("kind")?;
    let state: String = row.try_get("state")?;
    let origin: String = row.try_get("origin")?;
    let reason: Json<Value> = row.try_get("reason")?;
    let position: Option<Json<Value>> = row.try_get("position")?;
    Ok(ItemRow {
        item_id: row.try_get("item_id")?,
        ord: row.try_get("ord")?,
        kind: Kind::parse(&kind).ok_or(StoreError::Corrupt)?,
        topic_code: row.try_get("topic_code")?,
        section_id: row.try_get("section_id")?,
        pattern_id: row.try_get("pattern_id")?,
        error_code: row.try_get("error_code")?,
        minutes: row.try_get("minutes")?,
        reason: Reason::from_json(&reason.0).ok_or(StoreError::Corrupt)?,
        state: State::parse(&state).ok_or(StoreError::Corrupt)?,
        position: position.map(|json| Position::from_json(&json.0)),
        origin: match origin.as_str() {
            "rules" => Origin::Rules,
            "user" => Origin::User,
            _ => return Err(StoreError::Corrupt),
        },
        deferred_to: row.try_get("deferred_to")?,
    })
}

macro_rules! item_columns {
    () => {
        "item_id, ord, kind, topic_code, section_id, pattern_id, error_code, \
         minutes, reason, state, position, origin, deferred_to"
    };
}

/// Every row of the session, removed ones included, in order.
pub async fn items(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Vec<ItemRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        item_columns!(),
        " FROM daily_session_items \
         WHERE user_id = $1 AND session_id = $2 ORDER BY ord, item_id"
    );
    let rows = sqlx::query(sql)
        .bind(user_id)
        .bind(session_id)
        .fetch_all(conn)
        .await?;
    rows.iter().map(item_from).collect()
}

/// Writes a row: new, or every field that can change. An item that was done keeps the time it
/// was finished, because the rules read it as the time of study.
pub async fn put_item(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    item: &ItemRow,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO daily_session_items (item_id, session_id, user_id, ord, kind, topic_code, \
         section_id, pattern_id, error_code, minutes, reason, state, position, origin, \
         deferred_to, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) \
         ON CONFLICT (item_id) DO UPDATE SET ord = EXCLUDED.ord, kind = EXCLUDED.kind, \
          topic_code = EXCLUDED.topic_code, section_id = EXCLUDED.section_id, \
          pattern_id = EXCLUDED.pattern_id, error_code = EXCLUDED.error_code, \
          minutes = EXCLUDED.minutes, reason = EXCLUDED.reason, state = EXCLUDED.state, \
          position = EXCLUDED.position, origin = EXCLUDED.origin, \
          deferred_to = EXCLUDED.deferred_to, \
          updated_at = CASE \
           WHEN daily_session_items.state = 'done' AND EXCLUDED.state = 'done' \
           THEN daily_session_items.updated_at ELSE EXCLUDED.updated_at END \
         WHERE daily_session_items.user_id = EXCLUDED.user_id",
    )
    .bind(item.item_id)
    .bind(session_id)
    .bind(user_id)
    .bind(item.ord)
    .bind(item.kind.as_str())
    .bind(&item.topic_code)
    .bind(item.section_id)
    .bind(item.pattern_id)
    .bind(&item.error_code)
    .bind(item.minutes)
    .bind(Json(item.reason.to_json()))
    .bind(item.state.as_str())
    .bind(
        item.position
            .as_ref()
            .map(|position| Json(position.to_json())),
    )
    .bind(item.origin.as_str())
    .bind(item.deferred_to)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Takes the items out of the session for good (a rebuild replaces the ones the rules made).
pub async fn drop_items(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    item_ids: &[Uuid],
) -> Result<(), StoreError> {
    sqlx::query(
        "DELETE FROM daily_session_items \
         WHERE user_id = $1 AND session_id = $2 AND item_id = ANY($3)",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(item_ids)
    .execute(conn)
    .await?;
    Ok(())
}

/// Sets the sums of the session after a change and moves its version up when `bump`. Returns the
/// version now.
pub async fn save_summary(
    conn: &mut PgConnection,
    session_id: Uuid,
    minutes_planned: i32,
    state: &str,
    light: Option<bool>,
    bump: bool,
    now: OffsetDateTime,
) -> Result<i32, StoreError> {
    Ok(sqlx::query_scalar(
        "UPDATE daily_sessions SET minutes_planned = $2, state = $3, \
         light = COALESCE($4, light), version = version + $5, updated_at = $6 \
         WHERE session_id = $1 RETURNING version",
    )
    .bind(session_id)
    .bind(minutes_planned)
    .bind(state)
    .bind(light)
    .bind(i32::from(bump))
    .bind(now)
    .fetch_one(conn)
    .await?)
}

/// Items put off to this day, in the order they were put off.
pub async fn deferred_to(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<Vec<ItemRow>, StoreError> {
    let sql = concat!(
        "SELECT ",
        item_columns!(),
        " FROM daily_session_items \
         WHERE user_id = $1 AND deferred_to = $2 AND state = 'removed' \
         ORDER BY updated_at, item_id"
    );
    let rows = sqlx::query(sql)
        .bind(user_id)
        .bind(day)
        .fetch_all(conn)
        .await?;
    rows.iter().map(item_from).collect()
}

/// How many sessions the learner had before this day.
pub async fn sessions_before(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<i64, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM daily_sessions WHERE user_id = $1 AND study_date < $2",
    )
    .bind(user_id)
    .bind(day)
    .fetch_one(conn)
    .await?)
}

/// The latest instant before `before` that the learner studied: time spent, a finished grammar
/// session, a finished item of a daily session, a card review or a guided session with an attempt.
/// Time spent that began before `before` and went on after it counts up to that instant.
pub async fn last_activity_before(
    conn: &mut PgConnection,
    user_id: Uuid,
    before: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT max(at) FROM ( \
           SELECT max(LEAST(to_at, $2 - interval '1 microsecond')) AS at \
            FROM activity_intervals WHERE user_id = $1 AND from_at < $2 \
           UNION ALL SELECT max(finished_at) FROM grammar_sessions \
            WHERE user_id = $1 AND finished_at < $2 \
           UNION ALL SELECT max(updated_at) FROM daily_session_items \
            WHERE user_id = $1 AND state = 'done' AND updated_at < $2 \
           UNION ALL SELECT max(reviewed_at) FROM reviews \
            WHERE user_id = $1 AND undo_op_id IS NULL AND reviewed_at < $2 \
           UNION ALL SELECT max(finished_at) FROM guided_sessions \
            WHERE user_id = $1 AND attempt_id IS NOT NULL AND finished_at < $2 \
         ) found",
    )
    .bind(user_id)
    .bind(before)
    .fetch_one(conn)
    .await?)
}

/// The latest instant the learner did something of Listening.
pub async fn last_listening(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT max(at) FROM ( \
           SELECT max(to_at) AS at FROM activity_intervals \
            WHERE user_id = $1 AND kind LIKE 'listening%' AND to_at <= $2 \
           UNION ALL SELECT max(updated_at) FROM daily_session_items \
            WHERE user_id = $1 AND state = 'done' \
              AND kind IN ('listening_guided', 'listening_exercise') AND updated_at <= $2 \
           UNION ALL SELECT max(finished_at) FROM guided_sessions \
            WHERE user_id = $1 AND attempt_id IS NOT NULL AND finished_at <= $2 \
         ) found",
    )
    .bind(user_id)
    .bind(now)
    .fetch_one(conn)
    .await?)
}

/// An open error pattern of the learner with the counted errors it holds in the window.
#[derive(Debug, Clone)]
pub struct PatternCount {
    pub pattern_id: Uuid,
    pub code: String,
    pub count: i64,
}

/// The patterns that are still to fix (`new`, `fixing`, `relapsed`, not put off) with at least
/// `at_least` counted errors between `from` and `to`, most errors first.
pub async fn open_patterns(
    conn: &mut PgConnection,
    user_id: Uuid,
    from: OffsetDateTime,
    to: OffsetDateTime,
    at_least: i64,
) -> Result<Vec<PatternCount>, StoreError> {
    let sql = concat!(
        "SELECT p.id, p.code, count(e.id) AS errors FROM error_patterns p \
         JOIN error_instances e ON e.pattern_id = p.id AND e.user_id = p.user_id \
          AND e.occurred_at >= $2 AND e.occurred_at <= $3 AND ",
        counted_sql!(),
        " WHERE p.user_id = $1 AND p.status IN ('new', 'fixing', 'relapsed') \
           AND (p.deferred_until IS NULL OR p.deferred_until <= $3) \
         GROUP BY p.id, p.code HAVING count(e.id) >= $4 \
         ORDER BY errors DESC, p.id"
    );
    let rows = sqlx::query(sql)
        .bind(user_id)
        .bind(from)
        .bind(to)
        .bind(at_least)
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(PatternCount {
                pattern_id: row.try_get("id")?,
                code: row.try_get("code")?,
                count: row.try_get("errors")?,
            })
        })
        .collect()
}
