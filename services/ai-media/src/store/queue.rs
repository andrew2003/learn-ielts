//! The queue side of a job: claiming, progress, finishing, and the lease sweep. Every change of
//! state is one transaction with the event it causes. A finish is a conditional update, so a
//! worker that lost its job (cancelled, or the lease passed) changes nothing.

use common::events::Outbox;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreResult;
use super::events::{EVENT_JOB_COLUMNS, EventJob};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::JobOutput;
use crate::domain::profile::ProfileSnapshot;

/// A job a worker has taken.
#[derive(Debug, Clone)]
pub struct Claimed {
    pub id: Uuid,
    pub kind: String,
    pub input: Value,
    pub profile: Option<ProfileSnapshot>,
    /// 1 for the first run.
    pub attempt: i32,
    pub max_attempts: i32,
    pub trace_id: String,
    pub user_id: Option<Uuid>,
    pub has_fallback: bool,
    /// The job already moved to its fallback, and `profile` is that one.
    pub uses_fallback: bool,
    /// How many times it waited for its provider.
    pub waits: i32,
    pub created_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
struct ClaimRow {
    id: Uuid,
    kind: String,
    input: Value,
    profile: Option<Value>,
    attempts: i32,
    max_attempts: i32,
    trace_id: String,
    user_id: Option<Uuid>,
    has_fallback: bool,
    use_fallback: bool,
    waits: i32,
    created_at: OffsetDateTime,
}

/// A job of priority `night` is only picked while the local time of `$2` in the zone of the night
/// window is inside `[start, end)`; the window may wrap midnight, `start = end` is an empty
/// window and a disabled one never opens. With no row the window is 01:00 to 05:00 in
/// Asia/Ho_Chi_Minh. The gate is on picking a job (also one whose lease ran out), so a job that
/// is already running when the window closes finishes. A shadow job is only picked when no job
/// somebody asked for is waiting.
const CLAIM: &str = "WITH win AS ( \
        SELECT COALESCE(w.enabled, true) AS enabled, \
            COALESCE(w.start_minute, 60)::int AS s, COALESCE(w.end_minute, 300)::int AS e, \
            COALESCE(w.tz, 'Asia/Ho_Chi_Minh') AS tz \
        FROM (SELECT 1) AS one LEFT JOIN ai_night_window w ON w.id = 1), \
    local_time AS ( \
        SELECT win.enabled, win.s, win.e, \
            (EXTRACT(HOUR FROM ($2::timestamptz AT TIME ZONE win.tz))::int * 60 \
             + EXTRACT(MINUTE FROM ($2::timestamptz AT TIME ZONE win.tz))::int) AS m FROM win), \
    gate AS ( \
        SELECT enabled AND CASE WHEN s < e THEN m >= s AND m < e \
            WHEN s > e THEN m >= s OR m < e ELSE false END AS night_open FROM local_time), \
    picked AS ( \
        SELECT id FROM jobs \
        WHERE kind = ANY($1) AND ( \
            (state = 'queued' AND run_after <= $2) \
            OR (state = 'running' AND lease_until < $2 AND attempts < max_attempts)) \
            AND (priority <> 'night' OR (SELECT night_open FROM gate)) \
        ORDER BY shadow_of IS NOT NULL, CASE priority WHEN 'now' THEN 0 WHEN 'minutes' THEN 1 ELSE 2 END, run_after, id \
        LIMIT 1 FOR UPDATE SKIP LOCKED) \
    UPDATE jobs SET state = 'running', attempts = jobs.attempts + 1, locked_by = $3, \
        lease_until = $4, started_at = $2 \
    FROM picked WHERE jobs.id = picked.id \
    RETURNING jobs.id, jobs.kind, jobs.input, \
        CASE WHEN jobs.use_fallback THEN jobs.fallback_profile ELSE jobs.profile END AS profile, \
        jobs.attempts, jobs.max_attempts, jobs.trace_id, jobs.user_id, \
        jobs.fallback_profile IS NOT NULL AS has_fallback, jobs.use_fallback, jobs.waits, \
        jobs.created_at";

/// Takes the next job a worker may run, or none.
pub async fn claim(
    pool: &PgPool,
    kinds: &[String],
    worker: &str,
    now: OffsetDateTime,
    lease_until: OffsetDateTime,
) -> StoreResult<Option<Claimed>> {
    let mut transaction = pool.begin().await?;
    let row: Option<ClaimRow> = sqlx::query_as(CLAIM)
        .bind(kinds)
        .bind(now)
        .bind(worker)
        .bind(lease_until)
        .fetch_optional(&mut *transaction)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    sqlx::query(
        "UPDATE job_attempts SET finished_at = $2, code = $3 \
         WHERE job_id = $1 AND finished_at IS NULL",
    )
    .bind(row.id)
    .bind(now)
    .bind(JobCode::LeaseExpired.as_str())
    .execute(&mut *transaction)
    .await?;
    sqlx::query("INSERT INTO job_attempts (job_id, attempt, started_at) VALUES ($1, $2, $3)")
        .bind(row.id)
        .bind(row.attempts)
        .bind(now)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    let profile = match row.profile {
        Some(value) => Some(
            serde_json::from_value(value)
                .map_err(|error| super::StoreError::Data(error.to_string()))?,
        ),
        None => None,
    };
    Ok(Some(Claimed {
        id: row.id,
        kind: row.kind,
        input: row.input,
        profile,
        attempt: row.attempts,
        max_attempts: row.max_attempts,
        trace_id: row.trace_id,
        user_id: row.user_id,
        has_fallback: row.has_fallback,
        uses_fallback: row.use_fallback,
        waits: row.waits,
        created_at: row.created_at,
    }))
}

/// Fails the jobs whose lease passed after their last attempt. Returns how many.
pub async fn sweep_expired(
    pool: &PgPool,
    outbox: &Outbox,
    now: OffsetDateTime,
) -> StoreResult<usize> {
    let mut transaction = pool.begin().await?;
    let failed: Vec<EventJob> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE jobs SET state = 'failed', code = $2, retryable = true, finished_at = $1, \
         lease_until = NULL WHERE state = 'running' AND lease_until < $1 AND attempts >= max_attempts \
         RETURNING {EVENT_JOB_COLUMNS}"
    )))
    .bind(now)
    .bind(JobCode::LeaseExpired.as_str())
    .fetch_all(&mut *transaction)
    .await?;
    for job in &failed {
        sqlx::query(
            "UPDATE job_attempts SET finished_at = $2, code = $3 \
             WHERE job_id = $1 AND finished_at IS NULL",
        )
        .bind(job.id)
        .bind(now)
        .bind(JobCode::LeaseExpired.as_str())
        .execute(&mut *transaction)
        .await?;
        job.announce(
            outbox,
            &mut transaction,
            job.failed(JobCode::LeaseExpired, true),
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(failed.len())
}

/// Who holds a job and for which run. Every write of a worker is checked against it.
#[derive(Debug, Clone)]
pub struct Holder {
    pub job_id: Uuid,
    pub worker: String,
    pub attempt: i32,
}

const STILL_HELD: &str = "id = $1 AND state = 'running' AND locked_by = $2 AND attempts = $3";

/// `false` when the job was cancelled, or taken over after the lease passed.
pub async fn is_held(pool: &PgPool, holder: &Holder) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE {STILL_HELD})"
    )))
    .bind(holder.job_id)
    .bind(&holder.worker)
    .bind(holder.attempt)
    .fetch_one(pool)
    .await
}

pub async fn set_step(pool: &PgPool, holder: &Holder, step: &str) -> Result<(), sqlx::Error> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE jobs SET step = $4 WHERE {STILL_HELD}"
    )))
    .bind(holder.job_id)
    .bind(&holder.worker)
    .bind(holder.attempt)
    .bind(step)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct ProgressRow {
    before: i32,
    after: i32,
    #[sqlx(flatten)]
    job: EventJob,
}

/// Raises the progress (never lowers it) and extends the lease. A rise writes one event.
pub async fn report_progress(
    pool: &PgPool,
    outbox: &Outbox,
    holder: &Holder,
    progress: i32,
    lease_until: OffsetDateTime,
) -> StoreResult<()> {
    let mut transaction = pool.begin().await?;
    let row: Option<ProgressRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH old AS (SELECT id, progress FROM jobs WHERE {STILL_HELD} FOR UPDATE) \
         UPDATE jobs SET progress = GREATEST(jobs.progress, $4), lease_until = $5 \
         FROM old WHERE jobs.id = old.id \
         RETURNING old.progress AS before, jobs.progress AS after, \
             jobs.id, jobs.kind, jobs.requested_by, jobs.user_id, jobs.trace_id, \
             jobs.resource_type, jobs.resource_id, jobs.shadow_of IS NOT NULL AS is_shadow"
    )))
    .bind(holder.job_id)
    .bind(&holder.worker)
    .bind(holder.attempt)
    .bind(progress)
    .bind(lease_until)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(row) = row
        && row.after > row.before
    {
        row.job
            .announce(outbox, &mut transaction, row.job.progressed(row.after))
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}

/// What happens to a job after a failed attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Retry {
        run_after: OffsetDateTime,
    },
    /// Back to the queue for the fallback profile; this attempt does not count.
    SwitchToFallback {
        run_after: OffsetDateTime,
    },
    /// Back to the queue to wait for the provider; this attempt does not count.
    Wait {
        run_after: OffsetDateTime,
    },
    Fail,
}

/// Saves a success: the result row, the state and the event. `false` when the job was no longer
/// held (the result is dropped).
pub async fn finish_success(
    pool: &PgPool,
    outbox: &Outbox,
    holder: &Holder,
    output: &JobOutput,
    now: OffsetDateTime,
) -> StoreResult<bool> {
    let mut transaction = pool.begin().await?;
    let job: Option<EventJob> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE jobs SET state = 'succeeded', progress = 100, code = NULL, retryable = NULL, \
         finished_at = $4, lease_until = NULL WHERE {STILL_HELD} RETURNING {EVENT_JOB_COLUMNS}"
    )))
    .bind(holder.job_id)
    .bind(&holder.worker)
    .bind(holder.attempt)
    .bind(now)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(job) = job else {
        return Ok(false);
    };
    let meta = serde_json::to_value(&output.meta)
        .map_err(|error| super::StoreError::Data(error.to_string()))?;
    let warnings = serde_json::to_value(&output.warnings)
        .map_err(|error| super::StoreError::Data(error.to_string()))?;
    let version: i32 = sqlx::query_scalar(
        "INSERT INTO job_results (job_id, version, schema, meta, output, warnings, created_at) \
         SELECT $1, COALESCE(MAX(version), 0) + 1, $2, $3, $4, $5, $6 FROM job_results WHERE job_id = $1 \
         RETURNING version",
    )
    .bind(holder.job_id)
    .bind(&output.schema)
    .bind(&meta)
    .bind(&output.output)
    .bind(&warnings)
    .bind(now)
    .fetch_one(&mut *transaction)
    .await?;
    finish_attempt(&mut transaction, holder, now, None).await?;
    job.announce(outbox, &mut transaction, job.completed(version))
        .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Saves a failed attempt: back to the queue, or failed for good. `false` when the job was no
/// longer held.
pub async fn finish_error(
    pool: &PgPool,
    outbox: &Outbox,
    holder: &Holder,
    error: &JobError,
    next: Next,
    now: OffsetDateTime,
) -> StoreResult<bool> {
    let mut transaction = pool.begin().await?;
    let requeue = match next {
        Next::Retry { run_after } => Some((run_after, false, false)),
        Next::SwitchToFallback { run_after } => Some((run_after, true, false)),
        Next::Wait { run_after } => Some((run_after, false, true)),
        Next::Fail => None,
    };
    let job: Option<EventJob> =
        match requeue {
            Some((run_after, switches, waits)) => sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "UPDATE jobs SET state = 'queued', run_after = $4, code = $5, lease_until = NULL, \
                 locked_by = NULL, use_fallback = use_fallback OR $6, waits = waits + $7, \
                 max_attempts = max_attempts + $8 WHERE {STILL_HELD} RETURNING {EVENT_JOB_COLUMNS}"
            )))
            .bind(holder.job_id)
            .bind(&holder.worker)
            .bind(holder.attempt)
            .bind(run_after)
            .bind(error.code.as_str())
            .bind(switches)
            .bind(i32::from(waits))
            .bind(i32::from(switches || waits))
            .fetch_optional(&mut *transaction)
            .await?,
            None => sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "UPDATE jobs SET state = 'failed', code = $4, retryable = $5, finished_at = $6, \
                 lease_until = NULL WHERE {STILL_HELD} RETURNING {EVENT_JOB_COLUMNS}"
            )))
            .bind(holder.job_id)
            .bind(&holder.worker)
            .bind(holder.attempt)
            .bind(error.code.as_str())
            .bind(error.retryable)
            .bind(now)
            .fetch_optional(&mut *transaction)
            .await?,
        };
    let Some(job) = job else {
        return Ok(false);
    };
    finish_attempt(&mut transaction, holder, now, Some(error.code)).await?;
    if next == Next::Fail {
        job.announce(
            outbox,
            &mut transaction,
            job.failed(error.code, error.retryable),
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(true)
}

async fn finish_attempt(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    holder: &Holder,
    now: OffsetDateTime,
    code: Option<JobCode>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE job_attempts SET finished_at = $3, code = $4 WHERE job_id = $1 AND attempt = $2",
    )
    .bind(holder.job_id)
    .bind(holder.attempt)
    .bind(now)
    .bind(code.map(JobCode::as_str))
    .execute(&mut **transaction)
    .await?;
    Ok(())
}
