//! The study plan a learner saved. Every query carries `user_id`. Never logged.

use sqlx::{PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use crate::planner::study_plan::SavedPlan;

pub async fn find(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<SavedPlan>, StoreError> {
    let row = sqlx::query(
        "SELECT sessions_per_week, minutes, target_date FROM study_plans WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(SavedPlan {
            sessions_per_week: i32::from(row.try_get::<i16, _>("sessions_per_week")?),
            minutes: i32::from(row.try_get::<i16, _>("minutes")?),
            target_date: row.try_get("target_date")?,
        })
    })
    .transpose()
}

/// Replaces the whole plan.
pub async fn save(
    conn: &mut PgConnection,
    user_id: Uuid,
    sessions_per_week: i16,
    minutes: i16,
    target_date: Option<Date>,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO study_plans (user_id, sessions_per_week, minutes, target_date, updated_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_id) DO UPDATE SET sessions_per_week = EXCLUDED.sessions_per_week, \
          minutes = EXCLUDED.minutes, target_date = EXCLUDED.target_date, \
          updated_at = EXCLUDED.updated_at",
    )
    .bind(user_id)
    .bind(sessions_per_week)
    .bind(minutes)
    .bind(target_date)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The first day this learner had a study session.
pub async fn first_study_date(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<Date>, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT min(study_date) FROM daily_sessions WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(conn)
            .await?,
    )
}
