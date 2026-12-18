use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::domain::prefs::{Bands, ProfileData, Settings};

const SELECT_PROFILE: &str = "SELECT current_band, target_band, exam_date, weakest_skill, \
    minutes_per_day, days_per_week, onboarding_done, version FROM user_profiles WHERE user_id = $1";
const UPSERT_PROFILE: &str = "INSERT INTO user_profiles (user_id, current_band, target_band, exam_date, \
    weakest_skill, minutes_per_day, days_per_week, onboarding_done, updated_at) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
    ON CONFLICT (user_id) DO UPDATE SET current_band = EXCLUDED.current_band, \
    target_band = EXCLUDED.target_band, exam_date = EXCLUDED.exam_date, \
    weakest_skill = EXCLUDED.weakest_skill, minutes_per_day = EXCLUDED.minutes_per_day, \
    days_per_week = EXCLUDED.days_per_week, onboarding_done = EXCLUDED.onboarding_done, \
    updated_at = EXCLUDED.updated_at, version = user_profiles.version + 1 RETURNING version";
const SELECT_SETTINGS: &str = "SELECT explain_lang, reminder_time, theme, font_scale, shortcuts, \
    diagnose_limit, transcript_after_replays, dictation_level, voice_id, version \
    FROM user_settings WHERE user_id = $1";
const UPSERT_SETTINGS: &str = "INSERT INTO user_settings (user_id, explain_lang, reminder_time, theme, \
    font_scale, shortcuts, diagnose_limit, transcript_after_replays, dictation_level, voice_id, updated_at) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
    ON CONFLICT (user_id) DO UPDATE SET explain_lang = EXCLUDED.explain_lang, \
    reminder_time = EXCLUDED.reminder_time, theme = EXCLUDED.theme, font_scale = EXCLUDED.font_scale, \
    shortcuts = EXCLUDED.shortcuts, diagnose_limit = EXCLUDED.diagnose_limit, \
    transcript_after_replays = EXCLUDED.transcript_after_replays, \
    dictation_level = EXCLUDED.dictation_level, voice_id = EXCLUDED.voice_id, \
    updated_at = EXCLUDED.updated_at, version = user_settings.version + 1 RETURNING version";
const SELECT_VERSION_SUM: &str = "SELECT u.version + COALESCE(p.version, 0) + COALESCE(s.version, 0) \
    FROM users u LEFT JOIN user_profiles p ON p.user_id = u.id \
    LEFT JOIN user_settings s ON s.user_id = u.id WHERE u.id = $1";

#[derive(sqlx::FromRow)]
struct ProfileRow {
    current_band: serde_json::Value,
    target_band: serde_json::Value,
    exam_date: Option<Date>,
    weakest_skill: Option<String>,
    minutes_per_day: Option<i32>,
    days_per_week: Option<i32>,
    onboarding_done: bool,
    version: i32,
}

#[derive(sqlx::FromRow)]
struct SettingsRow {
    explain_lang: String,
    reminder_time: Option<String>,
    theme: String,
    font_scale: i32,
    shortcuts: bool,
    diagnose_limit: i32,
    transcript_after_replays: i32,
    dictation_level: String,
    voice_id: Option<Uuid>,
    version: i32,
}

/// The saved profile and its version; no row is the empty profile at version 0.
pub async fn profile(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<(ProfileData, i32), sqlx::Error> {
    let row: Option<ProfileRow> = sqlx::query_as(SELECT_PROFILE)
        .bind(user_id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map_or_else(
        || (ProfileData::default(), 0),
        |row| {
            (
                ProfileData {
                    current_band: Bands::from_stored(&row.current_band),
                    target_band: Bands::from_stored(&row.target_band),
                    exam_date: row.exam_date,
                    weakest_skill: row.weakest_skill,
                    minutes_per_day: row.minutes_per_day,
                    days_per_week: row.days_per_week,
                    onboarding_done: row.onboarding_done,
                },
                row.version,
            )
        },
    ))
}

/// Writes the whole profile; returns the new version.
pub async fn save_profile(
    connection: &mut PgConnection,
    user_id: Uuid,
    data: &ProfileData,
    now: OffsetDateTime,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(UPSERT_PROFILE)
        .bind(user_id)
        .bind(data.current_band.to_stored())
        .bind(data.target_band.to_stored())
        .bind(data.exam_date)
        .bind(data.weakest_skill.as_deref())
        .bind(data.minutes_per_day)
        .bind(data.days_per_week)
        .bind(data.onboarding_done)
        .bind(now)
        .fetch_one(connection)
        .await
}

/// The saved settings and their version; no row is the defaults at version 0.
pub async fn settings(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<(Settings, i32), sqlx::Error> {
    let row: Option<SettingsRow> = sqlx::query_as(SELECT_SETTINGS)
        .bind(user_id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map_or_else(
        || (Settings::default(), 0),
        |row| {
            (
                Settings {
                    explain_lang: row.explain_lang,
                    reminder_time: row.reminder_time,
                    theme: row.theme,
                    font_scale: row.font_scale,
                    shortcuts: row.shortcuts,
                    diagnose_limit: row.diagnose_limit,
                    transcript_after_replays: row.transcript_after_replays,
                    dictation_level: row.dictation_level,
                    voice_id: row.voice_id,
                },
                row.version,
            )
        },
    ))
}

/// Writes every setting; returns the new version.
pub async fn save_settings(
    connection: &mut PgConnection,
    user_id: Uuid,
    data: &Settings,
    now: OffsetDateTime,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(UPSERT_SETTINGS)
        .bind(user_id)
        .bind(&data.explain_lang)
        .bind(data.reminder_time.as_deref())
        .bind(&data.theme)
        .bind(data.font_scale)
        .bind(data.shortcuts)
        .bind(data.diagnose_limit)
        .bind(data.transcript_after_replays)
        .bind(&data.dictation_level)
        .bind(data.voice_id)
        .bind(now)
        .fetch_one(connection)
        .await
}

/// `users.version + profile version + settings version`: one number that only grows.
pub async fn version_sum(connection: &mut PgConnection, user_id: Uuid) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(SELECT_VERSION_SUM)
        .bind(user_id)
        .fetch_one(connection)
        .await
}
