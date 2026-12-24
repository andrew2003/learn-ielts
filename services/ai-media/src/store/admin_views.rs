//! What an administrator reads: the versions of a task with where they are, the task itself and
//! the report that compares a version with the active one. Numbers and settings only, never the
//! input or output of a job.

use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;

use super::profiles::{COLUMNS, load_version, to_u32, version_i32, version_of};
use crate::domain::flow::{FieldChange, Stage, changes, is_grading, shadow_supported};
use crate::domain::kinds::KindInfo;
use crate::domain::profile::Profile;

const MAX_VERSIONS: i64 = 200;

/// The settings of a version, without the fields that are not used.
#[derive(Debug, Clone, Serialize)]
pub struct ProfileView {
    pub version: u32,
    pub provider: String,
    pub model: String,
    pub params: Map<String, Value>,
    pub prompt_version: u32,
    pub mode: String,
}

impl From<Profile> for ProfileView {
    fn from(profile: Profile) -> Self {
        Self {
            version: profile.version,
            provider: profile.provider,
            model: profile.model,
            params: profile.params,
            prompt_version: profile.prompt_version,
            mode: profile.mode,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StepView {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub step: String,
    pub outcome: String,
    pub reason_code: Option<String>,
    pub actor: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionView {
    #[serde(flatten)]
    pub profile: ProfileView,
    pub stage: &'static str,
    pub percent: Option<u32>,
    pub shadow_limit: Option<u32>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub created_by: String,
    pub reason: Option<String>,
    pub active: bool,
    pub ever_active: bool,
    pub steps: Vec<StepView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskView {
    pub task: &'static str,
    pub capability: &'static str,
    pub grading: bool,
    pub shadow_supported: bool,
    pub active: Option<ProfileView>,
    pub candidate: Option<VersionView>,
    pub fallback_version: Option<u32>,
}

fn stage_of(stored: Option<Stage>, active: bool, was_active: bool) -> Stage {
    match stored {
        _ if active => Stage::Active,
        Some(Stage::Discarded) => Stage::Discarded,
        Some(stage) if !was_active && stage != Stage::Active => stage,
        _ => Stage::Retired,
    }
}

async fn steps_of(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
) -> Result<Vec<StepView>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT at, step, outcome, reason_code, actor FROM ai_profile_step_log \
         WHERE task = $1 AND version = $2 ORDER BY id",
    )
    .bind(task)
    .bind(version)
    .fetch_all(connection)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(StepView {
                at: row.try_get("at")?,
                step: row.try_get("step")?,
                outcome: row.try_get("outcome")?,
                reason_code: row.try_get("reason_code")?,
                actor: row.try_get("actor")?,
            })
        })
        .collect()
}

/// The versions of a task, newest first; only `only` when it is given.
async fn read_versions(
    connection: &mut PgConnection,
    task: &str,
    only: Option<i32>,
) -> Result<Vec<VersionView>, sqlx::Error> {
    let sql = format!(
        "SELECT {COLUMNS}, f.stage, f.percent, f.shadow_limit, \
         (a.version IS NOT NULL) AS is_active, \
         EXISTS (SELECT 1 FROM ai_profile_log l WHERE l.task = p.task \
             AND (l.to_version = p.version OR l.from_version = p.version)) AS was_active \
         FROM ai_profiles p \
         LEFT JOIN ai_profile_active a ON a.task = p.task AND a.version = p.version \
         LEFT JOIN ai_profile_flow f ON f.task = p.task AND f.version = p.version \
         WHERE p.task = $1 AND ($2::integer IS NULL OR p.version = $2) \
         ORDER BY p.version DESC LIMIT $3"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(task)
        .bind(only)
        .bind(MAX_VERSIONS)
        .fetch_all(&mut *connection)
        .await?;
    let mut versions = Vec::with_capacity(rows.len());
    for row in &rows {
        let active: bool = row.try_get("is_active")?;
        let was_active: bool = row.try_get("was_active")?;
        let stored: Option<String> = row.try_get("stage")?;
        let percent: Option<i32> = row.try_get("percent")?;
        let shadow_limit: Option<i32> = row.try_get("shadow_limit")?;
        let version = version_of(row, active)?;
        let number = version_i32(version.profile.version);
        versions.push(VersionView {
            stage: stage_of(stored.as_deref().and_then(Stage::parse), active, was_active).as_str(),
            percent: percent.map(to_u32),
            shadow_limit: shadow_limit.map(to_u32),
            created_at: version.created_at,
            created_by: version.created_by,
            reason: version.reason,
            active,
            ever_active: active || was_active,
            steps: steps_of(connection, task, number).await?,
            profile: version.profile.into(),
        });
    }
    Ok(versions)
}

pub async fn versions(
    connection: &mut PgConnection,
    task: &str,
) -> Result<Vec<VersionView>, sqlx::Error> {
    read_versions(connection, task, None).await
}

pub async fn version(
    connection: &mut PgConnection,
    task: &str,
    version: u32,
) -> Result<Option<VersionView>, sqlx::Error> {
    Ok(read_versions(connection, task, Some(version_i32(version)))
        .await?
        .pop())
}

pub async fn task(connection: &mut PgConnection, kind: &KindInfo) -> Result<TaskView, sqlx::Error> {
    let task = kind.name;
    let active: Option<i32> =
        sqlx::query_scalar("SELECT version FROM ai_profile_active WHERE task = $1")
            .bind(task)
            .fetch_optional(&mut *connection)
            .await?;
    let active = match active {
        Some(version) => load_version(connection, task, version).await?,
        None => None,
    };
    let candidate: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM ai_profile_flow WHERE task = $1 \
         AND stage IN ('capability', 'calibration', 'shadow', 'canary')",
    )
    .bind(task)
    .fetch_optional(&mut *connection)
    .await?;
    let candidate = match candidate {
        Some(number) => version(connection, task, to_u32(number)).await?,
        None => None,
    };
    let fallback: Option<Option<i32>> =
        sqlx::query_scalar("SELECT fallback_version FROM ai_task_settings WHERE task = $1")
            .bind(task)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(TaskView {
        task,
        capability: kind.capability.as_str(),
        grading: is_grading(task),
        shadow_supported: shadow_supported(task),
        active: active.map(ProfileView::from),
        candidate,
        fallback_version: fallback.flatten().map(to_u32),
    })
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Stats {
    pub jobs: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub avg_input_tokens: Option<f64>,
    pub avg_output_tokens: Option<f64>,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Shadowed {
    pub compared: i64,
    pub same_output: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Impact {
    pub task: String,
    pub version: u32,
    pub active_version: u32,
    pub changes: Vec<FieldChange>,
    pub candidate: Stats,
    pub baseline: Stats,
    pub shadow: Shadowed,
}

/// The jobs of one version since `since`. A job that moved to the fallback failed for its
/// version, and what the fallback spent is not the version's.
async fn stats(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
    since: OffsetDateTime,
    with_shadow: bool,
) -> Result<Stats, sqlx::Error> {
    sqlx::query_as(
        "SELECT count(*) AS jobs, \
         count(*) FILTER (WHERE j.state = 'succeeded' AND NOT j.use_fallback) AS succeeded, \
         count(*) FILTER (WHERE j.state = 'failed' OR j.use_fallback) AS failed, \
         (avg((r.meta->>'input_tokens')::numeric) FILTER (WHERE NOT j.use_fallback))::float8 \
             AS avg_input_tokens, \
         (avg((r.meta->>'output_tokens')::numeric) FILTER (WHERE NOT j.use_fallback))::float8 \
             AS avg_output_tokens, \
         (sum((r.meta->>'cost_usd')::numeric) FILTER (WHERE NOT j.use_fallback))::float8 \
             AS cost_usd \
         FROM jobs j LEFT JOIN LATERAL (SELECT meta FROM job_results WHERE job_id = j.id \
             ORDER BY version DESC LIMIT 1) r ON true \
         WHERE j.kind = $1 AND j.profile_version = $2 AND j.created_at >= $3 \
           AND ($4 OR j.shadow_of IS NULL)",
    )
    .bind(task)
    .bind(version)
    .bind(since)
    .bind(with_shadow)
    .fetch_one(connection)
    .await
}

/// `None` when the task has no such version or no active one.
pub async fn impact(
    connection: &mut PgConnection,
    task: &str,
    version: u32,
) -> Result<Option<Impact>, sqlx::Error> {
    let number = version_i32(version);
    let Some(candidate) = load_version(connection, task, number).await? else {
        return Ok(None);
    };
    let active: Option<i32> =
        sqlx::query_scalar("SELECT version FROM ai_profile_active WHERE task = $1")
            .bind(task)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(active) = active else {
        return Ok(None);
    };
    let Some(baseline) = load_version(connection, task, active).await? else {
        return Ok(None);
    };
    let since: OffsetDateTime = sqlx::query_scalar(
        "SELECT COALESCE(f.started_at, p.created_at) FROM ai_profiles p \
         LEFT JOIN ai_profile_flow f ON f.task = p.task AND f.version = p.version \
         WHERE p.task = $1 AND p.version = $2",
    )
    .bind(task)
    .bind(number)
    .fetch_one(&mut *connection)
    .await?;
    let shadow = sqlx::query_as(
        "SELECT count(*) AS compared, \
         count(*) FILTER (WHERE second.output IS NOT DISTINCT FROM first.output) AS same_output \
         FROM jobs s JOIN jobs o ON o.id = s.shadow_of \
         JOIN LATERAL (SELECT output FROM job_results WHERE job_id = s.id \
             ORDER BY version DESC LIMIT 1) second ON true \
         JOIN LATERAL (SELECT output FROM job_results WHERE job_id = o.id \
             ORDER BY version DESC LIMIT 1) first ON true \
         WHERE s.kind = $1 AND s.profile_version = $2 AND s.state = 'succeeded' \
           AND o.state = 'succeeded'",
    )
    .bind(task)
    .bind(number)
    .fetch_one(&mut *connection)
    .await?;
    Ok(Some(Impact {
        task: task.to_owned(),
        version,
        active_version: to_u32(active),
        changes: changes(&baseline, &candidate),
        candidate: stats(connection, task, number, since, true).await?,
        baseline: stats(connection, task, active, since, false).await?,
        shadow,
    }))
}
