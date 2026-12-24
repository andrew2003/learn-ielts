//! The copy of the study profile that `identity` owns. Every query carries `user_id`. No value
//! of a profile is ever logged.

use sqlx::{PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use crate::identity::{Bands, Profile};

/// A stored copy and how old it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Copy {
    pub profile: Profile,
    pub stale: bool,
    pub fetched_at: OffsetDateTime,
}

pub async fn find(conn: &mut PgConnection, user_id: Uuid) -> Result<Option<Copy>, StoreError> {
    let row = sqlx::query(
        "SELECT version, tz, locale, minutes_per_day, days_per_week, weakest_skill, exam_date, \
         current_band, current_listening, target_band, target_listening, chosen_minutes, \
         chosen_days, stale, fetched_at, reminder_time FROM learner_profiles WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        let exam_date: Option<Date> = row.try_get("exam_date")?;
        Ok(Copy {
            profile: Profile {
                version: row.try_get("version")?,
                tz: row.try_get("tz")?,
                locale: row.try_get("locale")?,
                minutes_per_day: row.try_get("minutes_per_day")?,
                days_per_week: row.try_get("days_per_week")?,
                weakest_skill: row.try_get("weakest_skill")?,
                exam_date,
                reminder_time: row.try_get("reminder_time")?,
                current_band: Bands {
                    overall: row.try_get("current_band")?,
                    listening: row.try_get("current_listening")?,
                },
                target_band: Bands {
                    overall: row.try_get("target_band")?,
                    listening: row.try_get("target_listening")?,
                },
                chosen_minutes: row.try_get("chosen_minutes")?,
                chosen_days: row.try_get("chosen_days")?,
            },
            stale: row.try_get("stale")?,
            fetched_at: row.try_get("fetched_at")?,
        })
    })
    .transpose()
}

/// Keeps what `identity` answered, fresh. A value the table refuses (a skill it does not know)
/// is an error of the caller's answer, not of this call: the caller keeps its old copy.
pub async fn save(
    conn: &mut PgConnection,
    user_id: Uuid,
    profile: &Profile,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO learner_profiles (user_id, version, tz, locale, minutes_per_day, \
         days_per_week, weakest_skill, exam_date, stale, fetched_at, current_band, \
         current_listening, target_band, target_listening, chosen_minutes, chosen_days, \
         reminder_time) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, false, $9, $10, $11, $12, $13, $14, $15, $16) \
         ON CONFLICT (user_id) DO UPDATE SET version = EXCLUDED.version, tz = EXCLUDED.tz, \
          locale = EXCLUDED.locale, minutes_per_day = EXCLUDED.minutes_per_day, \
          days_per_week = EXCLUDED.days_per_week, weakest_skill = EXCLUDED.weakest_skill, \
          exam_date = EXCLUDED.exam_date, stale = false, fetched_at = EXCLUDED.fetched_at, \
          current_band = EXCLUDED.current_band, current_listening = EXCLUDED.current_listening, \
          target_band = EXCLUDED.target_band, target_listening = EXCLUDED.target_listening, \
          chosen_minutes = EXCLUDED.chosen_minutes, chosen_days = EXCLUDED.chosen_days, \
          reminder_time = EXCLUDED.reminder_time",
    )
    .bind(user_id)
    .bind(profile.version)
    .bind(&profile.tz)
    .bind(&profile.locale)
    .bind(profile.minutes_per_day)
    .bind(profile.days_per_week)
    .bind(&profile.weakest_skill)
    .bind(profile.exam_date)
    .bind(now)
    .bind(profile.current_band.overall)
    .bind(profile.current_band.listening)
    .bind(profile.target_band.overall)
    .bind(profile.target_band.listening)
    .bind(profile.chosen_minutes)
    .bind(profile.chosen_days)
    .bind(profile.reminder_time)
    .execute(conn)
    .await?;
    Ok(())
}

/// The next call asks `identity` again. A user without a copy has nothing to mark.
pub async fn mark_stale(conn: &mut PgConnection, user_id: Uuid) -> Result<(), StoreError> {
    sqlx::query("UPDATE learner_profiles SET stale = true WHERE user_id = $1")
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(())
}
