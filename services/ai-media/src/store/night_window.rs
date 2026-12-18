//! The window in which jobs of priority `night` may be claimed: a start and an end in the minutes
//! of a day, in a time zone. The queue reads the row itself (see `queue::CLAIM`); this file reads
//! and changes it for the command and, later, the admin page.

use sqlx::PgPool;
use time::OffsetDateTime;

pub const DEFAULT_START_MINUTE: i16 = 60;
pub const DEFAULT_END_MINUTE: i16 = 300;
pub const DEFAULT_TZ: &str = "Asia/Ho_Chi_Minh";
pub const MAX_ACTOR_CHARS: usize = 60;
const MINUTES_IN_A_DAY: i16 = 1440;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub enabled: bool,
    pub start_minute: i16,
    pub end_minute: i16,
    pub tz: String,
    /// `None` while nobody changed the default.
    pub updated_by: Option<String>,
}

impl Window {
    fn default_window() -> Self {
        Self {
            enabled: true,
            start_minute: DEFAULT_START_MINUTE,
            end_minute: DEFAULT_END_MINUTE,
            tz: DEFAULT_TZ.to_owned(),
            updated_by: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WindowError {
    #[error("the time zone is not known to the database")]
    UnknownTimeZone,
    #[error("a time must be from 00:00 to 23:59")]
    BadMinute,
    #[error("the name of who changes the window must be 1 to 60 characters")]
    BadActor,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(sqlx::FromRow)]
struct Row {
    enabled: bool,
    start_minute: i16,
    end_minute: i16,
    tz: String,
    updated_by: String,
}

pub async fn get(pool: &PgPool) -> Result<Window, sqlx::Error> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT enabled, start_minute, end_minute, tz, updated_by FROM ai_night_window WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map_or_else(Window::default_window, |row| Window {
        enabled: row.enabled,
        start_minute: row.start_minute,
        end_minute: row.end_minute,
        tz: row.tz,
        updated_by: Some(row.updated_by),
    }))
}

async fn write(
    pool: &PgPool,
    window: &Window,
    actor: &str,
    now: OffsetDateTime,
) -> Result<(), WindowError> {
    if actor.trim().is_empty() || actor.chars().count() > MAX_ACTOR_CHARS {
        return Err(WindowError::BadActor);
    }
    for minute in [window.start_minute, window.end_minute] {
        if !(0..MINUTES_IN_A_DAY).contains(&minute) {
            return Err(WindowError::BadMinute);
        }
    }
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
            .bind(&window.tz)
            .fetch_one(pool)
            .await?;
    if !known {
        return Err(WindowError::UnknownTimeZone);
    }
    sqlx::query(
        "INSERT INTO ai_night_window \
            (id, enabled, start_minute, end_minute, tz, updated_at, updated_by) \
         VALUES (1, $1, $2, $3, $4, $5, $6) \
         ON CONFLICT (id) DO UPDATE SET enabled = EXCLUDED.enabled, \
            start_minute = EXCLUDED.start_minute, end_minute = EXCLUDED.end_minute, \
            tz = EXCLUDED.tz, updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by",
    )
    .bind(window.enabled)
    .bind(window.start_minute)
    .bind(window.end_minute)
    .bind(&window.tz)
    .bind(now)
    .bind(actor)
    .execute(pool)
    .await?;
    Ok(())
}

/// Sets the hours, and the zone when one is given; the window is switched on or off as it was.
pub async fn set_hours(
    pool: &PgPool,
    start_minute: i16,
    end_minute: i16,
    tz: Option<&str>,
    actor: &str,
    now: OffsetDateTime,
) -> Result<Window, WindowError> {
    let current = get(pool).await?;
    let window = Window {
        start_minute,
        end_minute,
        tz: tz.map_or(current.tz, str::to_owned),
        updated_by: Some(actor.to_owned()),
        enabled: current.enabled,
    };
    write(pool, &window, actor, now).await?;
    Ok(window)
}

/// Switches the window on or off. Off, night jobs wait and do not run at any hour.
pub async fn set_enabled(
    pool: &PgPool,
    enabled: bool,
    actor: &str,
    now: OffsetDateTime,
) -> Result<Window, WindowError> {
    let current = get(pool).await?;
    let window = Window {
        enabled,
        updated_by: Some(actor.to_owned()),
        ..current
    };
    write(pool, &window, actor, now).await?;
    Ok(window)
}
