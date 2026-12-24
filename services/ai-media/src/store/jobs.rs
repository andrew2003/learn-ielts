//! Creating, reading and cancelling jobs, and reading their results.

use common::events::Outbox;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::events::{EVENT_JOB_COLUMNS, EventJob};
use super::{StoreError, StoreResult};
use crate::domain::codes::JobCode;
use crate::domain::kinds::Priority;
use crate::domain::profile::ProfileSnapshot;

pub struct NewJob {
    pub id: Uuid,
    pub kind: String,
    pub priority: Priority,
    pub requested_by: String,
    pub user_id: Option<Uuid>,
    pub resource_type: String,
    pub resource_id: Uuid,
    pub dedupe_key: Option<String>,
    pub idempotency_key: Uuid,
    pub request_hash: Vec<u8>,
    pub input: Value,
    pub profile: Option<ProfileSnapshot>,
    /// The profile the job moves to when its provider is out.
    pub fallback: Option<ProfileSnapshot>,
    /// The second run of a candidate, if it is being tried out.
    pub shadow: Option<Shadow>,
    pub trace_id: String,
    pub now: OffsetDateTime,
}

/// A copy of a new job run with another profile. Its result is kept and nobody is told.
pub struct Shadow {
    pub id: Uuid,
    pub profile: ProfileSnapshot,
}

/// Who a shadow job belongs to: no service asked for it.
const SHADOW_REQUESTER: &str = "ai-media";

/// What `createJob` answers.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct JobHead {
    pub id: Uuid,
    pub state: String,
    pub profile_version: Option<i32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Created {
    New(JobHead),
    /// The same key and body again, or a live job with the same dedupe key.
    Existing(JobHead),
    /// The key was used for another body.
    Mismatch,
}

const INSERT: &str = "INSERT INTO jobs (id, kind, priority, state, requested_by, user_id, \
    resource_type, resource_id, dedupe_key, idempotency_key, request_hash, input, profile_version, \
    profile, trace_id, run_after, created_at, fallback_profile) \
    VALUES ($1, $2, $3, 'queued', $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $15, $16) \
    ON CONFLICT DO NOTHING";
/// The row lock makes the count below exact when two jobs arrive at once.
const LOCK_SHADOW: &str = "SELECT shadow_limit FROM ai_profile_flow \
    WHERE task = $1 AND version = $2 AND stage = 'shadow' FOR UPDATE";
const COUNT_SHADOWS: &str = "SELECT count(*) FROM jobs \
    WHERE kind = $1 AND profile_version = $2 AND shadow_of IS NOT NULL";
const INSERT_SHADOW: &str = "INSERT INTO jobs (id, kind, priority, state, requested_by, user_id, \
    resource_type, resource_id, idempotency_key, request_hash, input, profile_version, profile, \
    trace_id, run_after, created_at, shadow_of) \
    VALUES ($1, $2, $3, 'queued', $4, $5, $6, $7, $1, $8, $9, $10, $11, $12, $13, $13, $14)";
const BY_KEY: &str = "SELECT id, state, profile_version, request_hash FROM jobs \
    WHERE requested_by = $1 AND idempotency_key = $2";
const BY_DEDUPE: &str = "SELECT id, state, profile_version FROM jobs \
    WHERE requested_by = $1 AND kind = $2 AND dedupe_key = $3 AND state IN ('queued', 'running')";
const ATTEMPTS_OF_RACE: usize = 3;

#[derive(sqlx::FromRow)]
struct KeyRow {
    id: Uuid,
    state: String,
    profile_version: Option<i32>,
    request_hash: Vec<u8>,
}

async fn existing(pool: &PgPool, new: &NewJob) -> Result<Option<Created>, sqlx::Error> {
    let by_key: Option<KeyRow> = sqlx::query_as(BY_KEY)
        .bind(&new.requested_by)
        .bind(new.idempotency_key)
        .fetch_optional(pool)
        .await?;
    if let Some(row) = by_key {
        if row.request_hash != new.request_hash {
            return Ok(Some(Created::Mismatch));
        }
        return Ok(Some(Created::Existing(JobHead {
            id: row.id,
            state: row.state,
            profile_version: row.profile_version,
        })));
    }
    if let Some(dedupe_key) = &new.dedupe_key {
        let live: Option<JobHead> = sqlx::query_as(BY_DEDUPE)
            .bind(&new.requested_by)
            .bind(&new.kind)
            .bind(dedupe_key)
            .fetch_optional(pool)
            .await?;
        if let Some(head) = live {
            return Ok(Some(Created::Existing(head)));
        }
    }
    Ok(None)
}

fn snapshot_json(profile: &ProfileSnapshot) -> StoreResult<Value> {
    serde_json::to_value(profile).map_err(|error| StoreError::Data(error.to_string()))
}

fn version_column(profile: &ProfileSnapshot) -> i32 {
    i32::try_from(profile.version).unwrap_or(i32::MAX)
}

/// Adds the second run of `new`, unless the candidate has had as many as it may.
async fn add_shadow(
    transaction: &mut Transaction<'_, Postgres>,
    new: &NewJob,
    shadow: &Shadow,
) -> StoreResult<()> {
    let version = version_column(&shadow.profile);
    let limit: Option<Option<i32>> = sqlx::query_scalar(LOCK_SHADOW)
        .bind(&new.kind)
        .bind(version)
        .fetch_optional(&mut **transaction)
        .await?;
    let Some(limit) = limit.flatten() else {
        return Ok(());
    };
    let made: i64 = sqlx::query_scalar(COUNT_SHADOWS)
        .bind(&new.kind)
        .bind(version)
        .fetch_one(&mut **transaction)
        .await?;
    if made >= i64::from(limit) {
        return Ok(());
    }
    sqlx::query(INSERT_SHADOW)
        .bind(shadow.id)
        .bind(&new.kind)
        .bind(Priority::Minutes.as_str())
        .bind(SHADOW_REQUESTER)
        .bind(new.user_id)
        .bind(&new.resource_type)
        .bind(new.resource_id)
        .bind(&new.request_hash)
        .bind(&new.input)
        .bind(version)
        .bind(snapshot_json(&shadow.profile)?)
        .bind(&new.trace_id)
        .bind(new.now)
        .bind(new.id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

/// Answers a repeated call with the first job; inserts a new job otherwise.
pub async fn create(pool: &PgPool, new: &NewJob) -> StoreResult<Created> {
    let profile_json = new.profile.as_ref().map(snapshot_json).transpose()?;
    let fallback_json = new.fallback.as_ref().map(snapshot_json).transpose()?;
    let version = new.profile.as_ref().map(version_column);
    for _ in 0..ATTEMPTS_OF_RACE {
        if let Some(found) = existing(pool, new).await? {
            return Ok(found);
        }
        let mut transaction = pool.begin().await?;
        let inserted = sqlx::query(INSERT)
            .bind(new.id)
            .bind(&new.kind)
            .bind(new.priority.as_str())
            .bind(&new.requested_by)
            .bind(new.user_id)
            .bind(&new.resource_type)
            .bind(new.resource_id)
            .bind(&new.dedupe_key)
            .bind(new.idempotency_key)
            .bind(&new.request_hash)
            .bind(&new.input)
            .bind(version)
            .bind(&profile_json)
            .bind(&new.trace_id)
            .bind(new.now)
            .bind(&fallback_json)
            .execute(&mut *transaction)
            .await?;
        if inserted.rows_affected() == 1 {
            if let Some(shadow) = &new.shadow {
                add_shadow(&mut transaction, new, shadow).await?;
            }
            transaction.commit().await?;
            return Ok(Created::New(JobHead {
                id: new.id,
                state: "queued".to_owned(),
                profile_version: version,
            }));
        }
    }
    Err(StoreError::Data("a job could not be created".to_owned()))
}

/// A job as the person who owns it sees it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct JobRow {
    pub id: Uuid,
    pub kind: String,
    pub state: String,
    pub step: Option<String>,
    pub progress: i32,
    pub code: Option<String>,
    pub retryable: Option<bool>,
}

impl JobRow {
    pub fn to_json(&self) -> Value {
        json!({
            "job_id": self.id,
            "kind": self.kind,
            "state": self.state,
            "step": self.step,
            "progress": self.progress,
            "code": self.code,
            "retryable": self.retryable,
        })
    }
}

const ROW_COLUMNS: &str = "id, kind, state, step, progress, code, retryable";

/// The job when it belongs to `user`; a job with no user belongs to nobody.
pub async fn find_for_user(
    pool: &PgPool,
    id: Uuid,
    user: Uuid,
) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROW_COLUMNS} FROM jobs WHERE id = $1 AND user_id = $2 AND shadow_of IS NULL"
    )))
    .bind(id)
    .bind(user)
    .fetch_optional(pool)
    .await
}

#[derive(Debug)]
pub enum Cancelled {
    NotFound,
    /// Cancelled now, or cancelled before: the same answer.
    Done(JobRow),
    AlreadyDone,
}

/// One conditional update does the cancel; a worker that finishes later finds the job no
/// longer `running` and drops its result.
pub async fn cancel(
    pool: &PgPool,
    outbox: &Outbox,
    id: Uuid,
    user: Uuid,
    now: OffsetDateTime,
) -> StoreResult<Cancelled> {
    let mut transaction = pool.begin().await?;
    let changed: Option<EventJob> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE jobs SET state = 'cancelled', code = $3, retryable = false, finished_at = $4, \
         lease_until = NULL WHERE id = $1 AND user_id = $2 AND state IN ('queued', 'running') \
         AND shadow_of IS NULL RETURNING {EVENT_JOB_COLUMNS}"
    )))
    .bind(id)
    .bind(user)
    .bind(JobCode::Cancelled.as_str())
    .bind(now)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(job) = changed {
        sqlx::query(
            "UPDATE job_attempts SET finished_at = $2, code = $3 \
             WHERE job_id = $1 AND finished_at IS NULL",
        )
        .bind(id)
        .bind(now)
        .bind(JobCode::Cancelled.as_str())
        .execute(&mut *transaction)
        .await?;
        job.announce(
            outbox,
            &mut transaction,
            job.failed(JobCode::Cancelled, false),
        )
        .await?;
    }
    let row: Option<JobRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROW_COLUMNS} FROM jobs WHERE id = $1 AND user_id = $2 AND shadow_of IS NULL"
    )))
    .bind(id)
    .bind(user)
    .fetch_optional(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(match row {
        None => Cancelled::NotFound,
        Some(row) if row.state == "cancelled" => Cancelled::Done(row),
        Some(_) => Cancelled::AlreadyDone,
    })
}

pub enum ResultLookup {
    NotFound,
    /// The job has not succeeded: where it is, and for a failed job the code that ended it.
    NotReady {
        state: String,
        failure: Option<String>,
    },
    Found(Value),
}

#[derive(sqlx::FromRow)]
struct ResultRow {
    kind: String,
    state: String,
    code: Option<String>,
    version: Option<i32>,
    schema: Option<String>,
    meta: Option<Value>,
    output: Option<Value>,
    warnings: Option<Value>,
}

/// The latest result of a job that `service` created.
pub async fn result_for_service(
    pool: &PgPool,
    id: Uuid,
    service: &str,
) -> Result<ResultLookup, sqlx::Error> {
    let row: Option<ResultRow> = sqlx::query_as(
        "SELECT j.kind, j.state, j.code, r.version, r.schema, r.meta, r.output, r.warnings \
         FROM jobs j LEFT JOIN LATERAL ( \
             SELECT version, schema, meta, output, warnings FROM job_results \
             WHERE job_id = j.id ORDER BY version DESC LIMIT 1) r ON true \
         WHERE j.id = $1 AND j.requested_by = $2 AND j.shadow_of IS NULL",
    )
    .bind(id)
    .bind(service)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(ResultLookup::NotFound);
    };
    let failure = (row.state == "failed").then(|| row.code.clone()).flatten();
    let (true, Some(version), Some(schema), Some(meta), Some(warnings)) = (
        row.state == "succeeded",
        row.version,
        row.schema,
        row.meta,
        row.warnings,
    ) else {
        return Ok(ResultLookup::NotReady {
            state: row.state,
            failure,
        });
    };
    Ok(ResultLookup::Found(json!({
        "job_id": id,
        "kind": row.kind,
        "schema": schema,
        "result_version": version,
        "meta": meta,
        "output": row.output,
        "warnings": warnings,
    })))
}
