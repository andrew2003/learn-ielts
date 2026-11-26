//! Rows of `uploads`: one per file being sent in parts.

use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::filetype::{Format, Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadState {
    Open,
    Complete,
    Cancelled,
    Rejected,
}

impl UploadState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Complete => "complete",
            Self::Cancelled => "cancelled",
            Self::Rejected => "rejected",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "complete" => Self::Complete,
            "cancelled" => Self::Cancelled,
            "rejected" => Self::Rejected,
            _ => Self::Open,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UploadRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub filename: String,
    pub kind: Kind,
    pub size_bytes: i64,
    pub sha256: String,
    pub part_size_bytes: i64,
    pub part_count: i32,
    pub object_key: String,
    pub s3_upload_id: Option<String>,
    pub state: UploadState,
    pub file_id: Option<Uuid>,
    pub expires_at: OffsetDateTime,
}

impl UploadRow {
    /// An open upload past its time is treated as cancelled.
    pub fn is_live(&self, now: OffsetDateTime) -> bool {
        self.state == UploadState::Open && self.expires_at > now
    }
}

#[derive(sqlx::FromRow)]
struct Raw {
    id: Uuid,
    owner_id: Uuid,
    filename: String,
    kind: String,
    size_bytes: i64,
    sha256: String,
    part_size_bytes: i64,
    part_count: i32,
    object_key: String,
    s3_upload_id: Option<String>,
    state: String,
    file_id: Option<Uuid>,
    expires_at: OffsetDateTime,
}

impl Raw {
    fn into_row(self) -> Option<UploadRow> {
        Some(UploadRow {
            id: self.id,
            owner_id: self.owner_id,
            filename: self.filename,
            kind: Kind::parse(&self.kind)?,
            size_bytes: self.size_bytes,
            sha256: self.sha256,
            part_size_bytes: self.part_size_bytes,
            part_count: self.part_count,
            object_key: self.object_key,
            s3_upload_id: self.s3_upload_id,
            state: UploadState::parse(&self.state),
            file_id: self.file_id,
            expires_at: self.expires_at,
        })
    }
}

macro_rules! select_upload {
    ($tail:literal) => {
        concat!(
            "SELECT id, owner_id, filename, kind, size_bytes, sha256, part_size_bytes, part_count, \
             object_key, s3_upload_id, state, file_id, expires_at FROM uploads ",
            $tail
        )
    };
}

/// One value per open upload: the key a caller's two simultaneous requests for the same file
/// meet on.
pub async fn lock_owner(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("uploads:{owner_id}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The open upload of this owner for the same file, if any.
pub async fn find_open_same_file(
    pool: &PgPool,
    owner_id: Uuid,
    sha256: &str,
    size_bytes: i64,
) -> Result<Option<UploadRow>, sqlx::Error> {
    let raw: Option<Raw> = sqlx::query_as(select_upload!(
        "WHERE owner_id = $1 AND sha256 = $2 AND size_bytes = $3 AND state = 'open'"
    ))
    .bind(owner_id)
    .bind(sha256)
    .bind(size_bytes)
    .fetch_optional(pool)
    .await?;
    Ok(raw.and_then(Raw::into_row))
}

pub async fn find_open_same_file_in(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    sha256: &str,
    size_bytes: i64,
) -> Result<Option<UploadRow>, sqlx::Error> {
    let raw: Option<Raw> = sqlx::query_as(select_upload!(
        "WHERE owner_id = $1 AND sha256 = $2 AND size_bytes = $3 AND state = 'open'"
    ))
    .bind(owner_id)
    .bind(sha256)
    .bind(size_bytes)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(raw.and_then(Raw::into_row))
}

/// Open uploads of the owner that have not run out.
pub async fn count_live<'e, E>(
    executor: E,
    owner_id: Uuid,
    now: OffsetDateTime,
) -> Result<i64, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    sqlx::query_scalar(
        "SELECT count(*) FROM uploads WHERE owner_id = $1 AND state = 'open' AND expires_at > $2",
    )
    .bind(owner_id)
    .bind(now)
    .fetch_one(executor)
    .await
}

pub struct NewUpload<'a> {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub filename: &'a str,
    pub kind: Kind,
    pub size_bytes: i64,
    pub sha256: &'a str,
    pub part_size_bytes: i64,
    pub part_count: i32,
    pub object_key: &'a str,
    pub s3_upload_id: &'a str,
    pub expires_at: OffsetDateTime,
}

pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    upload: &NewUpload<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO uploads (id, owner_id, filename, kind, size_bytes, sha256, part_size_bytes, \
         part_count, object_key, s3_upload_id, state, expires_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'open', $11, $12, $12)",
    )
    .bind(upload.id)
    .bind(upload.owner_id)
    .bind(upload.filename)
    .bind(upload.kind.as_str())
    .bind(upload.size_bytes)
    .bind(upload.sha256)
    .bind(upload.part_size_bytes)
    .bind(upload.part_count)
    .bind(upload.object_key)
    .bind(upload.s3_upload_id)
    .bind(upload.expires_at)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn get_owned(
    pool: &PgPool,
    owner_id: Uuid,
    id: Uuid,
) -> Result<Option<UploadRow>, sqlx::Error> {
    let raw: Option<Raw> = sqlx::query_as(select_upload!("WHERE id = $1 AND owner_id = $2"))
        .bind(id)
        .bind(owner_id)
        .fetch_optional(pool)
        .await?;
    Ok(raw.and_then(Raw::into_row))
}

/// The row, locked until the transaction ends.
pub async fn lock_owned(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    id: Uuid,
) -> Result<Option<UploadRow>, sqlx::Error> {
    let raw: Option<Raw> =
        sqlx::query_as(select_upload!("WHERE id = $1 AND owner_id = $2 FOR UPDATE"))
            .bind(id)
            .bind(owner_id)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(raw.and_then(Raw::into_row))
}

pub async fn set_state(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    state: UploadState,
    reject_code: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE uploads SET state = $2, reject_code = $3, updated_at = $4 WHERE id = $1")
        .bind(id)
        .bind(state.as_str())
        .bind(reject_code)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn mark_complete(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    file_id: Uuid,
    format: Format,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE uploads SET state = 'complete', file_id = $2, format = $3, updated_at = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(file_id)
    .bind(format.as_str())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
