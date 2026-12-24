//! The graded attempts of a learner as the progress screens read them, and the part of the
//! grading inbox that fills them. Every query on an attempt carries `user_id`.

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use sqlx::types::Json;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeCount {
    #[serde(rename = "type")]
    pub kind: String,
    pub answered: i64,
    pub correct: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicCount {
    pub topic: String,
    pub answered: i64,
    pub correct: i64,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Row {
    pub attempt_id: Uuid,
    pub section_id: Uuid,
    pub skill: String,
    pub mode: String,
    pub submitted_at: OffsetDateTime,
    pub grade_version: i32,
    pub raw: i32,
    pub max: i32,
    pub band: Option<f64>,
    pub band_note: Option<String>,
    pub band_table_version: Option<i32>,
    pub flags: Vec<String>,
    pub source_kind: Option<String>,
    pub trust: Option<String>,
    pub by_type: Json<Vec<TypeCount>>,
    pub by_topic: Json<Vec<TopicCount>>,
    /// The calendar day of the submission in the zone the rows were asked for.
    #[sqlx(default)]
    pub local_day: Option<Date>,
}

/// A grading event whose attempt is not in the table yet.
#[derive(Debug, sqlx::FromRow)]
pub struct Due {
    pub event_id: Uuid,
    pub user_id: Uuid,
    pub attempt_id: Uuid,
    pub grade_version: i32,
    pub raw: i32,
    pub progress_failures: i32,
}

/// Events to read now, oldest first. Like the other reads of the inbox, this one is not about a
/// single learner: each row brings its own `user_id`.
pub async fn due(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Due>, sqlx::Error> {
    sqlx::query_as(
        "SELECT event_id, user_id, attempt_id, grade_version, raw, progress_failures \
         FROM graded_events WHERE progress_at IS NULL \
         AND (progress_retry_at IS NULL OR progress_retry_at <= $1) \
         ORDER BY received_at, event_id LIMIT $2",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(conn)
    .await
}

pub async fn stored_version(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempt_id: Uuid,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT grade_version FROM progress_attempts WHERE user_id = $1 AND attempt_id = $2",
    )
    .bind(user_id)
    .bind(attempt_id)
    .fetch_optional(conn)
    .await
}

/// Writes the attempt. A row of the same or a higher grade stays as it is.
pub async fn put(conn: &mut PgConnection, user_id: Uuid, row: &Row) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO progress_attempts AS kept (user_id, attempt_id, section_id, skill, mode, \
         submitted_at, grade_version, raw, max, band, band_note, band_table_version, flags, \
         source_kind, trust, by_type, by_topic) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, ROUND($10::float8::numeric, 1), $11, $12, \
         $13, $14, $15, $16, $17) \
         ON CONFLICT (user_id, attempt_id) DO UPDATE SET section_id = EXCLUDED.section_id, \
          skill = EXCLUDED.skill, mode = EXCLUDED.mode, submitted_at = EXCLUDED.submitted_at, \
          grade_version = EXCLUDED.grade_version, raw = EXCLUDED.raw, max = EXCLUDED.max, \
          band = EXCLUDED.band, band_note = EXCLUDED.band_note, \
          band_table_version = EXCLUDED.band_table_version, flags = EXCLUDED.flags, \
          source_kind = EXCLUDED.source_kind, trust = EXCLUDED.trust, \
          by_type = EXCLUDED.by_type, by_topic = EXCLUDED.by_topic \
         WHERE kept.grade_version < EXCLUDED.grade_version",
    )
    .bind(user_id)
    .bind(row.attempt_id)
    .bind(row.section_id)
    .bind(&row.skill)
    .bind(&row.mode)
    .bind(row.submitted_at)
    .bind(row.grade_version)
    .bind(row.raw)
    .bind(row.max)
    .bind(row.band)
    .bind(&row.band_note)
    .bind(row.band_table_version)
    .bind(&row.flags)
    .bind(&row.source_kind)
    .bind(&row.trust)
    .bind(&row.by_type)
    .bind(&row.by_topic)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn mark_done(
    conn: &mut PgConnection,
    event_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE graded_events SET progress_at = $2, progress_retry_at = NULL WHERE event_id = $1",
    )
    .bind(event_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn mark_failed(
    conn: &mut PgConnection,
    event_id: Uuid,
    retry_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE graded_events SET progress_failures = progress_failures + 1, \
         progress_retry_at = $2 WHERE event_id = $1 AND progress_at IS NULL",
    )
    .bind(event_id)
    .bind(retry_at)
    .execute(conn)
    .await?;
    Ok(())
}

/// Every graded attempt of the learner in one skill, oldest first.
pub async fn of_skill(
    conn: &mut PgConnection,
    user_id: Uuid,
    skill: &str,
    tz: &str,
) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as(
        "SELECT attempt_id, section_id, skill, mode, submitted_at, grade_version, raw, max, \
         band::float8 AS band, band_note, band_table_version, flags, source_kind, trust, \
         by_type, by_topic, (submitted_at AT TIME ZONE $3)::date AS local_day \
         FROM progress_attempts WHERE user_id = $1 AND skill = $2 \
         ORDER BY submitted_at, attempt_id",
    )
    .bind(user_id)
    .bind(skill)
    .bind(tz)
    .fetch_all(conn)
    .await
}

/// The newest times one of these grading tasks changed its model, at most `limit`.
pub async fn model_changes(
    conn: &mut PgConnection,
    task_prefixes: &[&str],
    since: Option<OffsetDateTime>,
    limit: i64,
) -> Result<Vec<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT occurred_at FROM model_changes \
         WHERE EXISTS (SELECT 1 FROM unnest($1::text[]) AS prefix \
             WHERE starts_with(task, prefix)) \
         AND ($2::timestamptz IS NULL OR occurred_at >= $2) \
         ORDER BY occurred_at DESC LIMIT $3",
    )
    .bind(task_prefixes)
    .bind(since)
    .bind(limit)
    .fetch_all(conn)
    .await
}

/// Keeps one change; the same event again changes nothing.
pub async fn add_model_change(
    conn: &mut PgConnection,
    event_id: Uuid,
    task: &str,
    version: i32,
    occurred_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO model_changes (event_id, task, version, occurred_at) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(event_id)
    .bind(task)
    .bind(version)
    .bind(occurred_at)
    .execute(conn)
    .await?;
    Ok(())
}
