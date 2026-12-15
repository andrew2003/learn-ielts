//! Band tables: versioned rows of data. An edit is a new version; a grade keeps the version it
//! was made with and is never recomputed.

use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::band::{self, BandRow, RowsError};

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveTable {
    pub version: i32,
    pub rows: Vec<BandRow>,
}

#[derive(Debug)]
pub enum InsertError {
    Invalid(RowsError),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for InsertError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error)
    }
}

/// The table new grades use for `skill`, if there is one.
pub async fn active(
    conn: &mut PgConnection,
    skill: &str,
) -> Result<Option<ActiveTable>, sqlx::Error> {
    let found: Option<(i32, Value)> =
        sqlx::query_as("SELECT version, rows FROM band_table_versions WHERE skill = $1 AND active")
            .bind(skill)
            .fetch_optional(conn)
            .await?;
    Ok(found.and_then(|(version, rows)| {
        band::validate_rows(&rows)
            .ok()
            .map(|rows| ActiveTable { version, rows })
    }))
}

/// One stored version of the table of `skill`, active or not.
pub async fn version(
    conn: &mut PgConnection,
    skill: &str,
    version: i32,
) -> Result<Option<ActiveTable>, sqlx::Error> {
    let found: Option<(i32, Value)> = sqlx::query_as(
        "SELECT version, rows FROM band_table_versions WHERE skill = $1 AND version = $2",
    )
    .bind(skill)
    .bind(version)
    .fetch_optional(conn)
    .await?;
    Ok(found.and_then(|(version, rows)| {
        band::validate_rows(&rows)
            .ok()
            .map(|rows| ActiveTable { version, rows })
    }))
}

/// A new version of the table of `skill`, checked before it is stored. With `activate` it
/// becomes the one new grades use. Returns the new version number. Nothing is stored when the
/// rows are refused.
pub async fn insert_version(
    pool: &PgPool,
    skill: &str,
    rows: &Value,
    note: &str,
    activate: bool,
    created_by: Option<Uuid>,
    now: OffsetDateTime,
) -> Result<i32, InsertError> {
    band::validate_rows(rows).map_err(InsertError::Invalid)?;
    let mut tx = pool.begin().await?;
    let version: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) + 1 FROM band_table_versions WHERE skill = $1",
    )
    .bind(skill)
    .fetch_one(&mut *tx)
    .await?;
    if activate {
        sqlx::query("UPDATE band_table_versions SET active = false WHERE skill = $1 AND active")
            .bind(skill)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO band_table_versions (skill, version, rows, note, created_at, created_by, \
         active) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(skill)
    .bind(version)
    .bind(rows)
    .bind(note)
    .bind(now)
    .bind(created_by)
    .bind(activate)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(version)
}
