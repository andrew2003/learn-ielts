//! Grades of attempts. A grade is only inserted; a later grade is a new version.

use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct NewGrade<'a> {
    pub id: Uuid,
    pub attempt_id: Uuid,
    pub grade_version: i32,
    pub raw: i32,
    pub max: i32,
    pub band: Option<f64>,
    pub band_table_version: Option<i32>,
    pub band_note: Option<&'a str>,
    pub flags: &'a [String],
    pub items: &'a Value,
    pub event_id: Uuid,
    /// The correction that made this grade; `None` for the first grade.
    pub correction_id: Option<Uuid>,
    pub now: OffsetDateTime,
}

/// Whether the grade was written (`false` when this version already exists).
pub async fn insert(conn: &mut PgConnection, grade: &NewGrade<'_>) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO attempt_grades (id, attempt_id, grade_version, raw, max, band, \
         band_table_version, band_note, flags, items, event_id, created_at, correction_id) \
         VALUES ($1, $2, $3, $4, $5, ROUND($6::float8::numeric, 1), $7, $8, $9, $10, $11, $12, $13) \
         ON CONFLICT (attempt_id, grade_version) DO NOTHING",
    )
    .bind(grade.id)
    .bind(grade.attempt_id)
    .bind(grade.grade_version)
    .bind(grade.raw)
    .bind(grade.max)
    .bind(grade.band)
    .bind(grade.band_table_version)
    .bind(grade.band_note)
    .bind(grade.flags)
    .bind(Json(grade.items))
    .bind(grade.event_id)
    .bind(grade.now)
    .bind(grade.correction_id)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn exists(conn: &mut PgConnection, attempt_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM attempt_grades WHERE attempt_id = $1)")
        .bind(attempt_id)
        .fetch_one(conn)
        .await
}

/// A stored grade, as the result and detail calls read it.
#[derive(Debug, sqlx::FromRow)]
pub struct GradeRow {
    pub grade_version: i32,
    pub created_at: OffsetDateTime,
    pub raw: i32,
    pub max: i32,
    pub band: Option<f64>,
    pub band_table_version: Option<i32>,
    pub band_note: Option<String>,
    pub flags: Vec<String>,
    pub items: Json<Value>,
    pub correction_id: Option<Uuid>,
}

/// The newest grade of the attempt.
pub async fn latest(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<Option<GradeRow>, sqlx::Error> {
    version(conn, attempt_id, None).await
}

/// One grade of the attempt: `grade_version`, or the newest when `None`.
pub async fn version(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    grade_version: Option<i32>,
) -> Result<Option<GradeRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT grade_version, created_at, raw, max, band::float8 AS band, band_table_version, \
                band_note, flags, items, correction_id \
         FROM attempt_grades \
         WHERE attempt_id = $1 AND ($2::integer IS NULL OR grade_version = $2) \
         ORDER BY grade_version DESC LIMIT 1",
    )
    .bind(attempt_id)
    .bind(grade_version)
    .fetch_optional(conn)
    .await
}
