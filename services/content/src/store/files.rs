//! Files of the owner: what an upload became, and what imports and sections use.

use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::filetype::{Format, Kind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub kind: Kind,
    pub format: Format,
    pub original_name: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub storage_key: String,
    pub pages: Option<i32>,
    pub duration_ms: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct Raw {
    id: Uuid,
    owner_id: Uuid,
    kind: String,
    format: String,
    original_name: String,
    size_bytes: i64,
    sha256: String,
    storage_key: String,
    pages: Option<i32>,
    duration_ms: Option<i32>,
}

impl Raw {
    fn into_row(self) -> Option<FileRow> {
        Some(FileRow {
            id: self.id,
            owner_id: self.owner_id,
            kind: Kind::parse(&self.kind)?,
            format: Format::parse(&self.format)?,
            original_name: self.original_name,
            size_bytes: self.size_bytes,
            sha256: self.sha256,
            storage_key: self.storage_key,
            pages: self.pages,
            duration_ms: self.duration_ms,
        })
    }
}

macro_rules! select_file {
    ($tail:literal) => {
        concat!(
            "SELECT id, owner_id, kind, format, original_name, size_bytes, sha256, storage_key, \
             pages, duration_ms FROM files ",
            $tail
        )
    };
}

pub struct NewFile<'a> {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub kind: Kind,
    pub format: Format,
    pub original_name: &'a str,
    pub size_bytes: i64,
    pub sha256: &'a str,
    pub storage_key: &'a str,
}

pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    file: &NewFile<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO files (id, owner_id, kind, format, original_name, size_bytes, sha256, storage_key, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(file.id)
    .bind(file.owner_id)
    .bind(file.kind.as_str())
    .bind(file.format.as_str())
    .bind(file.original_name)
    .bind(file.size_bytes)
    .bind(file.sha256)
    .bind(file.storage_key)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// A file of the owner that is not deleted.
pub async fn get_owned(
    pool: &PgPool,
    owner_id: Uuid,
    file_id: Uuid,
) -> Result<Option<FileRow>, sqlx::Error> {
    let raw: Option<Raw> = sqlx::query_as(select_file!(
        "WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL"
    ))
    .bind(file_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await?;
    Ok(raw.and_then(Raw::into_row))
}

pub async fn get_owned_in(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    file_id: Uuid,
) -> Result<Option<FileRow>, sqlx::Error> {
    let raw: Option<Raw> = sqlx::query_as(select_file!(
        "WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL"
    ))
    .bind(file_id)
    .bind(owner_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(raw.and_then(Raw::into_row))
}

pub async fn mark_deleted(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    file_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE files SET deleted_at = $3 WHERE id = $1 AND owner_id = $2")
        .bind(file_id)
        .bind(owner_id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Whether an import that is not in the trash, a section version or a kept original page uses the file. Locks the
/// file row first, so an import that is being made with it is waited for and then seen.
pub async fn is_in_use(
    tx: &mut Transaction<'_, Postgres>,
    file_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query("SELECT 1 FROM files WHERE id = $1 FOR UPDATE")
        .bind(file_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM section_audio WHERE file_id = $1) \
         OR EXISTS (SELECT 1 FROM test_originals WHERE file_id = $1) \
         OR EXISTS (SELECT 1 FROM import_files f JOIN imports i ON i.id = f.import_id \
                    WHERE f.file_id = $1 AND i.deleted_at IS NULL)",
    )
    .bind(file_id)
    .fetch_one(&mut **tx)
    .await
}
