//! AI profiles in the database. A version is an immutable row; "active" is a pointer per task.
//! Every change of a task locks its pointer row, so two of them at once get two versions and the
//! pointer ends on the last one committed. No row of `ai_profiles` or `ai_profile_log` is ever
//! updated or deleted. Every move of the pointer after the seed writes an event.

use std::sync::Arc;

use common::db::Service;
use common::events::{Clock, EnqueueError, NewEvent, Outbox, UuidV7Generator};
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction};
use time::OffsetDateTime;

use crate::domain::flow::{Refusal, is_grading};
use crate::domain::profile::{
    Profile, ProfileError, Profiles, STATE_ACTIVE, validate, validate_reason,
};

pub const ACTION_SEED: &str = "seed";
pub const ACTION_SET: &str = "set";
pub const ACTION_ROLLBACK: &str = "rollback";
pub const ACTION_ACTIVATE: &str = "activate";
pub const SEED_ACTOR: &str = "startup";
pub const ACTIVATED: &str = "ai-media.profile.activated.v1";
const MAX_LOG_LIMIT: i64 = 200;

#[derive(Debug, thiserror::Error)]
pub enum ProfileStoreError {
    #[error("database error")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Invalid(#[from] ProfileError),
    #[error("`{task}` has no profile yet: start the service once so it can seed one")]
    NoProfile { task: String },
    #[error("`{task}`: the values are the same as the active version, nothing changes")]
    Unchanged { task: String },
    #[error("`{task}`: nothing to go back to")]
    NothingToGoBack { task: String },
    #[error("`{task}`: that version does not exist")]
    UnknownVersion { task: String },
    #[error("`{task}`: that version is already the active one")]
    AlreadyActive { task: String },
    #[error("`{task}`: {code}, that version was never active", code = Refusal::NeverActive.code())]
    NeverActive { task: String },
    #[error(
        "`{task}`: {code}, a grading task changes only after calibration",
        code = Refusal::CalibrationRequired.code()
    )]
    CalibrationRequired { task: String },
    #[error("event error: {0}")]
    Event(#[from] EnqueueError),
}

/// What a `set` changes. A field left `None` keeps the value of the active version.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub prompt_version: Option<u32>,
    pub mode: Option<String>,
    /// `Some(value)` sets the key, `None` removes it.
    pub params: Vec<(String, Option<Value>)>,
}

/// One stored version with who made it and when.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredVersion {
    pub profile: Profile,
    pub created_at: OffsetDateTime,
    pub created_by: String,
    pub reason: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub at: OffsetDateTime,
    pub task: String,
    pub action: String,
    pub from_version: Option<i32>,
    pub to_version: i32,
    pub actor: String,
    pub reason: Option<String>,
}

/// What `seed_missing` did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeedReport {
    pub seeded: Vec<String>,
    /// Tasks that already have a stored profile and whose seed entry says something else.
    pub differing: Vec<String>,
}

pub(crate) const COLUMNS: &str = "p.task, p.version, p.provider, p.model, p.params, p.prompt_version, \
    p.mode, p.limits, p.fallback, p.created_at, p.created_by, p.reason";

pub(crate) fn to_u32(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(1)
}

fn to_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

pub(crate) fn version_of(row: &PgRow, active: bool) -> Result<StoredVersion, sqlx::Error> {
    Ok(StoredVersion {
        profile: Profile {
            task: row.try_get("task")?,
            version: to_u32(row.try_get("version")?),
            provider: row.try_get("provider")?,
            model: row.try_get("model")?,
            params: to_map(row.try_get("params")?),
            prompt_version: to_u32(row.try_get("prompt_version")?),
            mode: row.try_get("mode")?,
            limits: to_map(row.try_get("limits")?),
            fallback: row.try_get("fallback")?,
            state: STATE_ACTIVE.to_owned(),
        },
        created_at: row.try_get("created_at")?,
        created_by: row.try_get("created_by")?,
        reason: row.try_get("reason")?,
        active,
    })
}

pub(crate) fn version_i32(version: u32) -> i32 {
    i32::try_from(version).unwrap_or(i32::MAX)
}

/// The active profile of a task, in one query.
pub async fn active(pool: &PgPool, task: &str) -> Result<Option<Profile>, sqlx::Error> {
    let sql = format!(
        "SELECT {COLUMNS} FROM ai_profile_active a \
         JOIN ai_profiles p ON p.task = a.task AND p.version = a.version WHERE a.task = $1"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(task)
        .fetch_optional(pool)
        .await?;
    row.map(|row| version_of(&row, true).map(|stored| stored.profile))
        .transpose()
}

/// Every active profile, sorted by task.
pub async fn list_active(pool: &PgPool) -> Result<Vec<Profile>, sqlx::Error> {
    let sql = format!(
        "SELECT {COLUMNS} FROM ai_profile_active a \
         JOIN ai_profiles p ON p.task = a.task AND p.version = a.version ORDER BY p.task"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await?;
    rows.iter()
        .map(|row| version_of(row, true).map(|stored| stored.profile))
        .collect()
}

/// Every version of a task, oldest first.
pub async fn history(pool: &PgPool, task: &str) -> Result<Vec<StoredVersion>, sqlx::Error> {
    let sql = format!(
        "SELECT {COLUMNS}, (a.version IS NOT NULL) AS is_active FROM ai_profiles p \
         LEFT JOIN ai_profile_active a ON a.task = p.task AND a.version = p.version \
         WHERE p.task = $1 ORDER BY p.version"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(task)
        .fetch_all(pool)
        .await?;
    rows.iter()
        .map(|row| version_of(row, row.try_get("is_active")?))
        .collect()
}

/// The log, newest first. `limit` is cut to 200.
pub async fn log(
    pool: &PgPool,
    task: Option<&str>,
    limit: i64,
) -> Result<Vec<LogLine>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT at, task, action, from_version, to_version, actor, reason FROM ai_profile_log \
         WHERE ($1::text IS NULL OR task = $1) ORDER BY id DESC LIMIT $2",
    )
    .bind(task)
    .bind(limit.clamp(1, MAX_LOG_LIMIT))
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(LogLine {
                at: row.try_get("at")?,
                task: row.try_get("task")?,
                action: row.try_get("action")?,
                from_version: row.try_get("from_version")?,
                to_version: row.try_get("to_version")?,
                actor: row.try_get("actor")?,
                reason: row.try_get("reason")?,
            })
        })
        .collect()
}

pub(crate) async fn insert_version(
    tx: &mut Transaction<'_, Postgres>,
    profile: &Profile,
    actor: &str,
    reason: Option<&str>,
    now: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO ai_profiles (task, version, provider, model, params, prompt_version, mode, \
         limits, fallback, created_at, created_by, reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT DO NOTHING",
    )
    .bind(&profile.task)
    .bind(version_i32(profile.version))
    .bind(&profile.provider)
    .bind(&profile.model)
    .bind(Value::Object(profile.params.clone()))
    .bind(version_i32(profile.prompt_version))
    .bind(&profile.mode)
    .bind(Value::Object(profile.limits.clone()))
    .bind(&profile.fallback)
    .bind(now)
    .bind(actor)
    .bind(reason)
    .execute(&mut **tx)
    .await?;
    Ok(done.rows_affected())
}

/// One line to add to the log.
struct Entry<'a> {
    task: &'a str,
    action: &'a str,
    from: Option<i32>,
    to: i32,
    actor: &'a str,
    reason: Option<&'a str>,
    now: OffsetDateTime,
}

async fn write_log(
    tx: &mut Transaction<'_, Postgres>,
    entry: &Entry<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ai_profile_log (at, task, action, from_version, to_version, actor, reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(entry.now)
    .bind(entry.task)
    .bind(entry.action)
    .bind(entry.from)
    .bind(entry.to)
    .bind(entry.actor)
    .bind(entry.reason)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn same_content(a: &Profile, b: &Profile) -> bool {
    a.provider == b.provider
        && a.model == b.model
        && a.params == b.params
        && a.prompt_version == b.prompt_version
        && a.mode == b.mode
        && a.limits == b.limits
        && a.fallback == b.fallback
}

/// Gives every task of the seed list that has no stored profile its first one. A task that has
/// one is left alone; when the seed entry says something else, its name is reported.
pub async fn seed_missing(
    pool: &PgPool,
    seed: &Profiles,
    now: OffsetDateTime,
) -> Result<SeedReport, sqlx::Error> {
    let mut report = SeedReport::default();
    for profile in seed.all() {
        if let Some(stored) = active(pool, &profile.task).await? {
            if !same_content(&stored, &profile) {
                report.differing.push(profile.task.clone());
            }
            continue;
        }
        let mut tx = pool.begin().await?;
        insert_version(&mut tx, &profile, SEED_ACTOR, None, now).await?;
        let pointer = sqlx::query(
            "INSERT INTO ai_profile_active (task, version) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(&profile.task)
        .bind(version_i32(profile.version))
        .execute(&mut *tx)
        .await?;
        if pointer.rows_affected() == 1 {
            let entry = Entry {
                task: &profile.task,
                action: ACTION_SEED,
                from: None,
                to: version_i32(profile.version),
                actor: SEED_ACTOR,
                reason: None,
                now,
            };
            write_log(&mut tx, &entry).await?;
            report.seeded.push(profile.task.clone());
        }
        tx.commit().await?;
    }
    Ok(report)
}

/// Locks the pointer of the task and returns its active version.
pub(crate) async fn lock_active(
    connection: &mut PgConnection,
    task: &str,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar("SELECT version FROM ai_profile_active WHERE task = $1 FOR UPDATE")
        .bind(task)
        .fetch_optional(connection)
        .await
}

/// The number of the next version of a task.
pub(crate) async fn next_version(
    connection: &mut PgConnection,
    task: &str,
) -> Result<i32, sqlx::Error> {
    let top: Option<i32> =
        sqlx::query_scalar("SELECT max(version) FROM ai_profiles WHERE task = $1")
            .bind(task)
            .fetch_one(connection)
            .await?;
    Ok(top.unwrap_or(0).saturating_add(1))
}

/// Whether the version is, or has been, the active one.
pub(crate) async fn ever_active(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ai_profile_log \
             WHERE task = $1 AND (to_version = $2 OR from_version = $2)) \
         OR EXISTS (SELECT 1 FROM ai_profile_active WHERE task = $1 AND version = $2)",
    )
    .bind(task)
    .bind(version)
    .fetch_one(connection)
    .await
}

pub(crate) async fn load_version(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
) -> Result<Option<Profile>, sqlx::Error> {
    let sql = format!("SELECT {COLUMNS} FROM ai_profiles p WHERE p.task = $1 AND p.version = $2");
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(task)
        .bind(version)
        .fetch_optional(connection)
        .await?;
    row.map(|row| version_of(&row, true).map(|stored| stored.profile))
        .transpose()
}

fn apply(base: &Profile, change: &Change) -> Profile {
    let mut next = base.clone();
    if let Some(provider) = &change.provider {
        next.provider.clone_from(provider);
    }
    if let Some(model) = &change.model {
        next.model.clone_from(model);
    }
    if let Some(version) = change.prompt_version {
        next.prompt_version = version;
    }
    if let Some(mode) = &change.mode {
        next.mode.clone_from(mode);
    }
    for (key, value) in &change.params {
        match value {
            Some(value) => {
                next.params.insert(key.clone(), value.clone());
            }
            None => {
                next.params.remove(key);
            }
        }
    }
    next
}

/// A clock that shows the time the caller already decided on.
struct At(OffsetDateTime);

impl Clock for At {
    fn now(&self) -> OffsetDateTime {
        self.0
    }
}

/// One move of the pointer of a task.
pub(crate) struct Move<'a> {
    pub task: &'a str,
    pub action: &'a str,
    pub from: i32,
    pub to: i32,
    pub actor: &'a str,
    pub reason: Option<&'a str>,
    pub now: OffsetDateTime,
}

/// Moves the pointer, which the caller has locked, writes the log and the event, and drops a
/// fallback that is now the active version.
pub(crate) async fn move_pointer(
    tx: &mut Transaction<'_, Postgres>,
    change: &Move<'_>,
) -> Result<(), ProfileStoreError> {
    sqlx::query("UPDATE ai_profile_active SET version = $2 WHERE task = $1")
        .bind(change.task)
        .bind(change.to)
        .execute(&mut **tx)
        .await?;
    let entry = Entry {
        task: change.task,
        action: change.action,
        from: Some(change.from),
        to: change.to,
        actor: change.actor,
        reason: change.reason,
        now: change.now,
    };
    write_log(tx, &entry).await?;
    sqlx::query(
        "UPDATE ai_task_settings SET fallback_version = NULL, updated_at = $3, updated_by = $4 \
         WHERE task = $1 AND fallback_version = $2",
    )
    .bind(change.task)
    .bind(change.to)
    .bind(change.now)
    .bind(change.actor)
    .execute(&mut **tx)
    .await?;
    let outbox = Outbox::with_sources(
        Service::AiMedia,
        Arc::new(At(change.now)),
        Arc::new(UuidV7Generator),
    );
    let event = NewEvent {
        name: ACTIVATED.to_owned(),
        payload: json!({"task": change.task, "profile_version": change.to}),
        user_id: None,
        trace_id: common::trace::current(),
    };
    outbox.enqueue(tx, event).await?;
    Ok(())
}

fn no_profile(task: &str) -> ProfileStoreError {
    ProfileStoreError::NoProfile {
        task: task.to_owned(),
    }
}

/// Adds version `max + 1` made from the active one and moves the pointer to it.
pub async fn set(
    pool: &PgPool,
    task: &str,
    change: &Change,
    actor: &str,
    reason: Option<&str>,
    now: OffsetDateTime,
) -> Result<Profile, ProfileStoreError> {
    if is_grading(task) {
        return Err(ProfileStoreError::CalibrationRequired {
            task: task.to_owned(),
        });
    }
    if let Some(reason) = reason {
        validate_reason(task, reason)?;
    }
    let mut tx = pool.begin().await?;
    let current = lock_active(&mut tx, task)
        .await?
        .ok_or_else(|| no_profile(task))?;
    let base = load_version(&mut tx, task, current)
        .await?
        .ok_or_else(|| no_profile(task))?;
    let mut next = apply(&base, change);
    validate(&next)?;
    if same_content(&base, &next) {
        return Err(ProfileStoreError::Unchanged {
            task: task.to_owned(),
        });
    }
    let version = next_version(&mut tx, task).await?;
    next.version = to_u32(version);
    insert_version(&mut tx, &next, actor, reason, now).await?;
    let change = Move {
        task,
        action: ACTION_SET,
        from: current,
        to: version,
        actor,
        reason,
        now,
    };
    move_pointer(&mut tx, &change).await?;
    tx.commit().await?;
    Ok(next)
}

/// Moves the pointer to a version that was active before: `to`, else the one that was active
/// before the current one took over. Nothing is added or removed.
pub async fn rollback(
    pool: &PgPool,
    task: &str,
    to: Option<u32>,
    actor: &str,
    reason: Option<&str>,
    now: OffsetDateTime,
) -> Result<Profile, ProfileStoreError> {
    let mut tx = pool.begin().await?;
    let profile = rollback_in(&mut tx, task, to, actor, reason, now).await?;
    tx.commit().await?;
    Ok(profile)
}

/// [`rollback`] inside the caller's transaction.
pub async fn rollback_in(
    tx: &mut Transaction<'_, Postgres>,
    task: &str,
    to: Option<u32>,
    actor: &str,
    reason: Option<&str>,
    now: OffsetDateTime,
) -> Result<Profile, ProfileStoreError> {
    if let Some(reason) = reason {
        validate_reason(task, reason)?;
    }
    let current = lock_active(tx, task)
        .await?
        .ok_or_else(|| no_profile(task))?;
    let target = match to {
        Some(version) => version_i32(version),
        None => {
            let from: Option<Option<i32>> = sqlx::query_scalar(
                "SELECT from_version FROM ai_profile_log \
                 WHERE task = $1 AND action IN ('set', 'activate') AND to_version = $2 \
                 ORDER BY id DESC LIMIT 1",
            )
            .bind(task)
            .bind(current)
            .fetch_optional(&mut **tx)
            .await?;
            from.flatten()
                .ok_or_else(|| ProfileStoreError::NothingToGoBack {
                    task: task.to_owned(),
                })?
        }
    };
    if target == current {
        return Err(ProfileStoreError::AlreadyActive {
            task: task.to_owned(),
        });
    }
    let profile =
        load_version(tx, task, target)
            .await?
            .ok_or_else(|| ProfileStoreError::UnknownVersion {
                task: task.to_owned(),
            })?;
    if !ever_active(tx, task, target).await? {
        return Err(ProfileStoreError::NeverActive {
            task: task.to_owned(),
        });
    }
    let change = Move {
        task,
        action: ACTION_ROLLBACK,
        from: current,
        to: target,
        actor,
        reason,
        now,
    };
    move_pointer(tx, &change).await?;
    Ok(profile)
}
