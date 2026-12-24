//! The changes an administrator makes to the profile of a task: a new draft, one step towards
//! active, dropping a candidate, choosing the fallback. Each runs inside the caller's transaction
//! and starts by locking the pointer of the task, so two at once happen one after the other.

use serde_json::{Map, Value};
use sqlx::{PgConnection, Postgres, Transaction};
use time::OffsetDateTime;

use super::profiles::{
    self, ACTION_ACTIVATE, Move, ProfileStoreError, ever_active, insert_version, load_version,
    lock_active, next_version, to_u32, version_i32,
};
use crate::adapters::ProviderStatus;
use crate::domain::flow::{
    Finished, REASON_NO_SAMPLE, REASON_NOT_SUPPORTED, Refusal, Stage, calibration_step, is_grading,
    shadow_supported,
};
use crate::domain::kinds::kind_info;
use crate::domain::profile::{
    Profile, ProfileError, STATE_ACTIVE, allowed_providers, validate, validate_reason,
};

const PASS: &str = "pass";
const FAIL: &str = "fail";
const SKIPPED: &str = "skipped";

#[derive(Debug, thiserror::Error)]
pub enum FlowError {
    #[error("database error")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Profile(#[from] ProfileStoreError),
    #[error("{0}")]
    Invalid(#[from] ProfileError),
    #[error("that version does not exist")]
    UnknownVersion,
    /// Refused, and nothing was written.
    #[error("{}", .0.code())]
    Refused(Refusal),
}

/// What a new draft is made of.
#[derive(Debug, Clone)]
pub struct Draft<'a> {
    pub task: &'a str,
    pub provider: String,
    pub model: String,
    pub prompt_version: u32,
    pub mode: String,
    pub params: Map<String, Value>,
    pub reason: Option<String>,
}

/// One step of a version.
#[derive(Debug, Clone, Copy)]
pub struct Advance<'a> {
    pub task: &'a str,
    pub version: u32,
    /// The stage the caller saw.
    pub expected: Stage,
    pub percent: u32,
    pub shadow_limit: u32,
    pub confirm: Option<&'a str>,
    pub actor: &'a str,
}

struct Step<'a> {
    task: &'a str,
    version: i32,
    step: Stage,
    outcome: &'a str,
    reason_code: Option<&'a str>,
    actor: &'a str,
    now: OffsetDateTime,
}

async fn log_step(connection: &mut PgConnection, step: &Step<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ai_profile_step_log (at, task, version, step, outcome, reason_code, actor) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(step.now)
    .bind(step.task)
    .bind(step.version)
    .bind(step.step.as_str())
    .bind(step.outcome)
    .bind(step.reason_code)
    .bind(step.actor)
    .execute(connection)
    .await?;
    Ok(())
}

async fn locked(connection: &mut PgConnection, task: &str) -> Result<i32, FlowError> {
    lock_active(connection, task)
        .await?
        .ok_or(FlowError::Refused(Refusal::NoProfile))
}

async fn version_of(
    connection: &mut PgConnection,
    task: &str,
    version: u32,
) -> Result<Profile, FlowError> {
    load_version(connection, task, version_i32(version))
        .await?
        .ok_or(FlowError::UnknownVersion)
}

pub(crate) async fn stage_of(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
) -> Result<Option<Stage>, sqlx::Error> {
    let stage: Option<String> =
        sqlx::query_scalar("SELECT stage FROM ai_profile_flow WHERE task = $1 AND version = $2")
            .bind(task)
            .bind(version)
            .fetch_optional(connection)
            .await?;
    Ok(stage.as_deref().and_then(Stage::parse))
}

/// Adds the next version as a draft. Nothing that runs changes.
pub async fn create_draft(
    tx: &mut Transaction<'_, Postgres>,
    draft: Draft<'_>,
    actor: &str,
    now: OffsetDateTime,
) -> Result<u32, FlowError> {
    let task = draft.task;
    let current = locked(tx, task).await?;
    let base = version_of(tx, task, to_u32(current)).await?;
    let version = next_version(tx, task).await?;
    let profile = Profile {
        task: task.to_owned(),
        version: to_u32(version),
        provider: draft.provider,
        model: draft.model,
        params: draft.params,
        prompt_version: draft.prompt_version,
        mode: draft.mode,
        limits: base.limits,
        fallback: None,
        state: STATE_ACTIVE.to_owned(),
    };
    let capable = kind_info(task).is_some_and(|info| {
        allowed_providers(info.capability).contains(&profile.provider.as_str())
    });
    if !capable {
        return Err(FlowError::Refused(Refusal::CapabilityMissing));
    }
    validate(&profile)?;
    if let Some(reason) = &draft.reason {
        validate_reason(task, reason)?;
    }
    insert_version(tx, &profile, actor, draft.reason.as_deref(), now).await?;
    sqlx::query(
        "INSERT INTO ai_profile_flow (task, version, stage, started_at, updated_at) \
         VALUES ($1, $2, $3, $4, $4)",
    )
    .bind(task)
    .bind(version)
    .bind(Stage::Draft.as_str())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let step = Step {
        task,
        version,
        step: Stage::Draft,
        outcome: PASS,
        reason_code: None,
        actor,
        now,
    };
    log_step(tx, &step).await?;
    Ok(profile.version)
}

/// The finished jobs of a candidate: the second runs, or the real ones of the canary. A canary
/// job that had to move to the fallback counts as failed, whatever the fallback did.
async fn finished(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
    shadow: bool,
) -> Result<Finished, sqlx::Error> {
    let (total, failed): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE state = 'failed' OR use_fallback) FROM jobs \
         WHERE kind = $1 AND profile_version = $2 AND (shadow_of IS NOT NULL) = $3 \
           AND (state IN ('succeeded', 'failed') OR use_fallback)",
    )
    .bind(task)
    .bind(version)
    .bind(shadow)
    .fetch_one(connection)
    .await?;
    Ok(Finished { total, failed })
}

fn usable(profile: &Profile, providers: &[ProviderStatus]) -> bool {
    providers
        .iter()
        .any(|status| status.configured && status.provider == profile.provider)
        && validate(profile).is_ok()
}

async fn other_candidate(
    connection: &mut PgConnection,
    task: &str,
    version: i32,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ai_profile_flow WHERE task = $1 AND version <> $2 \
         AND stage IN ('capability', 'calibration', 'shadow', 'canary'))",
    )
    .bind(task)
    .bind(version)
    .fetch_one(connection)
    .await
}

/// Moves a version one step. A step that fails on its own rules leaves a line in the log and
/// comes back as `Some`: the caller keeps the transaction.
pub async fn advance(
    tx: &mut Transaction<'_, Postgres>,
    advance: &Advance<'_>,
    providers: &[ProviderStatus],
    now: OffsetDateTime,
) -> Result<Option<Refusal>, FlowError> {
    let task = advance.task;
    let current = locked(tx, task).await?;
    let profile = version_of(tx, task, advance.version).await?;
    let version = version_i32(advance.version);
    let stage = stage_of(tx, task, version).await?;
    let next = stage
        .filter(|stage| *stage == advance.expected)
        .and_then(Stage::next)
        .ok_or(FlowError::Refused(Refusal::StageChanged))?;
    let line = |outcome: &'static str, reason_code: Option<&'static str>| Step {
        task,
        version,
        step: next,
        outcome,
        reason_code,
        actor: advance.actor,
        now,
    };
    let mut percent = None;
    let mut shadow_limit = None;
    let (outcome, reason) = match next {
        Stage::Capability => {
            if other_candidate(tx, task, version).await? {
                return Err(FlowError::Refused(Refusal::CandidateInProgress));
            }
            if !usable(&profile, providers) {
                return refuse(tx, &line(FAIL, None), Refusal::CapabilityMissing).await;
            }
            (PASS, None)
        }
        Stage::Calibration => match calibration_step(task) {
            Ok(reason) => (SKIPPED, Some(reason)),
            Err(refusal) => return refuse(tx, &line(FAIL, None), refusal).await,
        },
        Stage::Shadow if shadow_supported(task) => {
            shadow_limit = Some(version_i32(advance.shadow_limit));
            (PASS, None)
        }
        Stage::Shadow => (SKIPPED, Some(REASON_NOT_SUPPORTED)),
        Stage::Canary => {
            let tried = finished(tx, task, version, true).await?;
            if tried.all_failed() {
                return refuse(tx, &line(FAIL, None), Refusal::ShadowFailed).await;
            }
            percent = Some(version_i32(advance.percent));
            (PASS, (tried.total == 0).then_some(REASON_NO_SAMPLE))
        }
        Stage::Active => {
            if finished(tx, task, version, false).await?.all_failed() {
                return refuse(tx, &line(FAIL, None), Refusal::CanaryFailed).await;
            }
            if advance.confirm != Some(task) {
                return Err(FlowError::Refused(Refusal::ConfirmationMismatch));
            }
            let change = Move {
                task,
                action: ACTION_ACTIVATE,
                from: current,
                to: version,
                actor: advance.actor,
                reason: None,
                now,
            };
            profiles::move_pointer(tx, &change).await?;
            (PASS, None)
        }
        Stage::Draft | Stage::Retired | Stage::Discarded => {
            return Err(FlowError::Refused(Refusal::StageChanged));
        }
    };
    sqlx::query(
        "UPDATE ai_profile_flow SET stage = $3, percent = COALESCE($4, percent), \
         shadow_limit = COALESCE($5, shadow_limit), \
         started_at = CASE WHEN $6 THEN $7 ELSE started_at END, updated_at = $7 \
         WHERE task = $1 AND version = $2",
    )
    .bind(task)
    .bind(version)
    .bind(next.as_str())
    .bind(percent)
    .bind(shadow_limit)
    .bind(next == Stage::Capability)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    log_step(tx, &line(outcome, reason)).await?;
    Ok(None)
}

async fn refuse(
    connection: &mut PgConnection,
    line: &Step<'_>,
    refusal: Refusal,
) -> Result<Option<Refusal>, FlowError> {
    let step = Step {
        reason_code: Some(refusal.code()),
        ..*line
    };
    log_step(connection, &step).await?;
    Ok(Some(refusal))
}

/// Drops a version that was never active. Dropping it twice is the same as once; `false` says
/// that nothing changed.
pub async fn discard(
    tx: &mut Transaction<'_, Postgres>,
    task: &str,
    version: u32,
    actor: &str,
    now: OffsetDateTime,
) -> Result<bool, FlowError> {
    locked(tx, task).await?;
    version_of(tx, task, version).await?;
    let version = version_i32(version);
    if ever_active(tx, task, version).await? {
        return Err(FlowError::Refused(Refusal::VersionWasActive));
    }
    if stage_of(tx, task, version).await? == Some(Stage::Discarded) {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO ai_profile_flow (task, version, stage, started_at, updated_at) \
         VALUES ($1, $2, $3, $4, $4) \
         ON CONFLICT (task, version) DO UPDATE SET stage = EXCLUDED.stage, \
         updated_at = EXCLUDED.updated_at",
    )
    .bind(task)
    .bind(version)
    .bind(Stage::Discarded.as_str())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let step = Step {
        task,
        version,
        step: Stage::Discarded,
        outcome: PASS,
        reason_code: None,
        actor,
        now,
    };
    log_step(tx, &step).await?;
    Ok(true)
}

/// Chooses, or with `None` removes, the version a job moves to when its provider is out. The
/// answer is the choice that was there before.
pub async fn set_fallback(
    tx: &mut Transaction<'_, Postgres>,
    task: &str,
    version: Option<u32>,
    actor: &str,
    now: OffsetDateTime,
) -> Result<Option<u32>, FlowError> {
    let current = locked(tx, task).await?;
    if let Some(version) = version {
        if is_grading(task) {
            return Err(FlowError::Refused(Refusal::GradingHasNoFallback));
        }
        version_of(tx, task, version).await?;
        let version = version_i32(version);
        if version == current {
            return Err(FlowError::Refused(Refusal::SameAsActive));
        }
        if !ever_active(tx, task, version).await? {
            return Err(FlowError::Refused(Refusal::NeverActive));
        }
    }
    let previous: Option<Option<i32>> =
        sqlx::query_scalar("SELECT fallback_version FROM ai_task_settings WHERE task = $1")
            .bind(task)
            .fetch_optional(&mut **tx)
            .await?;
    sqlx::query(
        "INSERT INTO ai_task_settings (task, fallback_version, updated_at, updated_by) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (task) DO UPDATE SET \
         fallback_version = EXCLUDED.fallback_version, updated_at = EXCLUDED.updated_at, \
         updated_by = EXCLUDED.updated_by",
    )
    .bind(task)
    .bind(version.map(version_i32))
    .bind(now)
    .bind(actor)
    .execute(&mut **tx)
    .await?;
    Ok(previous.flatten().map(to_u32))
}
