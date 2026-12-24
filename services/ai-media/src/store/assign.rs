//! Which profile a new job gets: the active one, or the candidate for the users of a canary,
//! with the fallback of the task and the candidate a second run would use.

use sqlx::PgPool;
use uuid::Uuid;

use super::profiles::{active, load_version, to_u32};
use crate::domain::flow::{Stage, in_canary, is_grading};
use crate::domain::profile::Profile;

#[derive(Debug, Clone, PartialEq)]
pub struct Assigned {
    pub profile: Profile,
    pub fallback: Option<Profile>,
    /// The candidate that runs the job a second time, unseen, while it is in `shadow`.
    pub shadow: Option<Profile>,
}

/// `None` when the task has no active profile.
pub async fn assign(
    pool: &PgPool,
    task: &str,
    user: Option<Uuid>,
) -> Result<Option<Assigned>, sqlx::Error> {
    let Some(mut profile) = active(pool, task).await? else {
        return Ok(None);
    };
    let mut connection = pool.acquire().await?;
    let tried: Option<(i32, String, Option<i32>)> = sqlx::query_as(
        "SELECT version, stage, percent FROM ai_profile_flow \
         WHERE task = $1 AND stage IN ('shadow', 'canary')",
    )
    .bind(task)
    .fetch_optional(&mut *connection)
    .await?;
    let mut shadow = None;
    if let Some((version, stage, percent)) = tried {
        match Stage::parse(&stage) {
            Some(Stage::Shadow) => {
                shadow = load_version(&mut connection, task, version).await?;
            }
            Some(Stage::Canary)
                if user.is_some_and(|user| in_canary(task, user, percent.map_or(0, to_u32))) =>
            {
                if let Some(candidate) = load_version(&mut connection, task, version).await? {
                    profile = candidate;
                }
            }
            _ => {}
        }
    }
    let mut fallback = None;
    if !is_grading(task) {
        let version: Option<Option<i32>> =
            sqlx::query_scalar("SELECT fallback_version FROM ai_task_settings WHERE task = $1")
                .bind(task)
                .fetch_optional(&mut *connection)
                .await?;
        if let Some(version) = version.flatten() {
            fallback = load_version(&mut connection, task, version)
                .await?
                .filter(|fallback| fallback.version != profile.version);
        }
    }
    Ok(Some(Assigned {
        profile,
        fallback,
        shadow,
    }))
}
