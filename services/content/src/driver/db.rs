//! SQL of the import driver. Every statement names the import; the driver reads and writes only
//! what belongs to the import it is working on.

use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::flow::{ImportKind, Step};

/// A step an import asked for and nobody has answered yet.
#[derive(Debug, Clone)]
pub struct AskedStep {
    pub import_id: Uuid,
    pub owner_id: Uuid,
    pub kind: ImportKind,
    pub step: Step,
    pub attempt: i32,
    pub input_hash: Vec<u8>,
}

#[derive(sqlx::FromRow)]
struct AskedRow {
    import_id: Uuid,
    owner_id: Uuid,
    kind: String,
    name: String,
    attempt: i32,
    input_hash: Vec<u8>,
}

/// The asked step of each live import (of one import when `only` is given), oldest first.
pub async fn asked_steps(
    pool: &PgPool,
    only: Option<Uuid>,
    limit: i64,
) -> Result<Vec<AskedStep>, sqlx::Error> {
    let rows: Vec<AskedRow> = sqlx::query_as(
        "SELECT s.import_id, i.owner_id, i.kind, s.name, s.attempt, s.input_hash \
         FROM import_steps s JOIN imports i ON i.id = s.import_id \
         WHERE s.scope = '' AND s.status IN ('pending', 'running') AND s.input_hash IS NOT NULL \
           AND i.deleted_at IS NULL AND ($1::uuid IS NULL OR s.import_id = $1) \
         ORDER BY i.created_at, s.import_id LIMIT $2",
    )
    .bind(only)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(AskedStep {
                import_id: row.import_id,
                owner_id: row.owner_id,
                kind: ImportKind::parse(&row.kind)?,
                step: Step::parse(&row.name)?,
                attempt: row.attempt,
                input_hash: row.input_hash,
            })
        })
        .collect())
}

/// One file of an import.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FileInfo {
    pub id: Uuid,
    pub kind: String,
    pub storage_key: String,
    pub original_name: String,
    pub scan_state: String,
    pub audio_test: Option<i32>,
    pub audio_part: Option<i32>,
    /// Set for a file that was bad twice: it is left out of every step.
    pub rejected: bool,
    pub problem_code: Option<String>,
}

async fn files_where(
    pool: &PgPool,
    import_id: Uuid,
    rejected: bool,
) -> Result<Vec<FileInfo>, sqlx::Error> {
    sqlx::query_as(
        "SELECT f.id, f.kind, f.storage_key, f.original_name, f.scan_state, \
                i.audio_test, i.audio_part, (i.rejected_at IS NOT NULL) AS rejected, i.problem_code \
         FROM import_files i JOIN files f ON f.id = i.file_id \
         WHERE i.import_id = $1 AND f.deleted_at IS NULL AND (i.rejected_at IS NOT NULL) = $2 \
         ORDER BY i.slot",
    )
    .bind(import_id)
    .bind(rejected)
    .fetch_all(pool)
    .await
}

/// The files the steps work on: a rejected file is left out.
pub async fn files(pool: &PgPool, import_id: Uuid) -> Result<Vec<FileInfo>, sqlx::Error> {
    files_where(pool, import_id, false).await
}

/// The files that were left out after two bad tries.
pub async fn rejected_files(pool: &PgPool, import_id: Uuid) -> Result<Vec<FileInfo>, sqlx::Error> {
    files_where(pool, import_id, true).await
}

/// One page of the import, numbered in reading order across all its PDF files.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PageInfo {
    pub file_id: Uuid,
    pub pdf_page: i32,
    pub printed_number: Option<String>,
    pub storage_key: String,
    pub clean_key: Option<String>,
    pub role: Option<String>,
}

impl PageInfo {
    /// What later steps read or send: the copy without QR boxes when there is one.
    pub fn image_key(&self) -> &str {
        self.clean_key.as_deref().unwrap_or(&self.storage_key)
    }
}

pub async fn pages(pool: &PgPool, import_id: Uuid) -> Result<Vec<PageInfo>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.file_id, p.pdf_page, p.printed_number, p.storage_key, p.clean_key, p.role \
         FROM import_pages p JOIN import_files f ON f.import_id = p.import_id AND f.file_id = p.file_id \
         WHERE p.import_id = $1 AND f.rejected_at IS NULL ORDER BY f.slot, p.pdf_page",
    )
    .bind(import_id)
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct JobRow {
    pub id: Uuid,
    pub scope: String,
    pub kind: String,
    pub job_id: Option<Uuid>,
    pub state: String,
    pub code: Option<String>,
    pub retryable: Option<bool>,
    pub page: Option<i32>,
}

pub async fn job_rows(
    pool: &PgPool,
    import_id: Uuid,
    step: Step,
    attempt: i32,
    phase: &str,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, scope, kind, job_id, state, code, retryable, page FROM import_jobs \
         WHERE import_id = $1 AND step = $2 AND attempt = $3 AND phase = $4 ORDER BY scope",
    )
    .bind(import_id)
    .bind(step.as_str())
    .bind(attempt)
    .bind(phase)
    .fetch_all(pool)
    .await
}

pub struct NewJobRow<'a> {
    pub id: Uuid,
    pub import_id: Uuid,
    pub step: Step,
    pub attempt: i32,
    pub input_hash: &'a [u8],
    pub phase: &'a str,
    pub scope: &'a str,
    pub kind: &'a str,
    pub now: OffsetDateTime,
}

pub async fn insert_job_row(pool: &PgPool, row: &NewJobRow<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO import_jobs (id, import_id, step, attempt, input_hash, phase, scope, kind, \
         state, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'new', $9) \
         ON CONFLICT (import_id, step, attempt, phase, scope) DO NOTHING",
    )
    .bind(row.id)
    .bind(row.import_id)
    .bind(row.step.as_str())
    .bind(row.attempt)
    .bind(row.input_hash)
    .bind(row.phase)
    .bind(row.scope)
    .bind(row.kind)
    .bind(row.now)
    .execute(pool)
    .await?;
    Ok(())
}

/// What an end-of-job event that came before the job id was written holds: outcome, code,
/// retryable and page.
type EarlyEvent = (String, Option<String>, Option<bool>, Option<i32>);

/// Remembers the job id and, when its end-of-job event came first, applies that event.
pub async fn mark_waiting(
    pool: &PgPool,
    row_id: Uuid,
    job_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE import_jobs SET job_id = $2, state = 'waiting' WHERE id = $1 AND state = 'new'",
    )
    .bind(row_id)
    .bind(job_id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 1 {
        let early: Option<EarlyEvent> = sqlx::query_as(
            "DELETE FROM import_job_events WHERE job_id = $1 \
             RETURNING outcome, code, retryable, page",
        )
        .bind(job_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((outcome, code, retryable, page)) = early {
            sqlx::query(
                "UPDATE import_jobs SET state = $2, code = $3, retryable = $4, finished_at = $5, \
                 page = $6 WHERE id = $1",
            )
            .bind(row_id)
            .bind(outcome)
            .bind(code)
            .bind(retryable)
            .bind(now)
            .bind(page)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}

pub async fn fail_job_row(
    pool: &PgPool,
    row_id: Uuid,
    code: &str,
    retryable: bool,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE import_jobs SET state = 'failed', code = $2, retryable = $3, finished_at = $4 \
         WHERE id = $1 AND state IN ('new', 'waiting')",
    )
    .bind(row_id)
    .bind(code)
    .bind(retryable)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// A job that has waited longer than `cutoff` allows ends with `TIMEOUT`, so a lost event never
/// leaves an import waiting for ever.
pub async fn time_out_jobs(pool: &PgPool, cutoff: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE import_jobs SET state = 'failed', code = 'TIMEOUT', retryable = true, \
         finished_at = now() WHERE state IN ('new', 'waiting') AND created_at < $1",
    )
    .bind(cutoff)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Takes the lock that keeps two instances from driving the same import. The lock belongs to
/// the connection, so it is taken and released on the same one.
pub async fn try_lock_import(
    conn: &mut PgConnection,
    import_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
        .bind(format!("content-import-driver:{import_id}"))
        .fetch_one(conn)
        .await
}

pub async fn unlock_import(conn: &mut PgConnection, import_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT pg_advisory_unlock(hashtextextended($1, 0))")
        .bind(format!("content-import-driver:{import_id}"))
        .fetch_one(conn)
        .await
}

/// The result column of a done step, when it holds JSON.
pub async fn step_result(
    pool: &PgPool,
    import_id: Uuid,
    step: Step,
) -> Result<Option<Value>, sqlx::Error> {
    let row: Option<Option<Value>> = sqlx::query_scalar(
        "SELECT result FROM import_steps WHERE import_id = $1 AND name = $2 AND scope = '' \
         AND status = 'done'",
    )
    .bind(import_id)
    .bind(step.as_str())
    .fetch_optional(pool)
    .await?;
    Ok(row.flatten())
}

pub async fn set_scan_state(
    pool: &PgPool,
    owner_id: Uuid,
    file_id: Uuid,
    state: &str,
    pages: Option<i32>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE files SET scan_state = $3, pages = COALESCE(pages, $4) \
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(file_id)
    .bind(owner_id)
    .bind(state)
    .bind(pages)
    .execute(pool)
    .await?;
    Ok(())
}

pub struct PageWrite<'a> {
    pub id: Uuid,
    pub import_id: Uuid,
    pub file_id: Uuid,
    pub pdf_page: i32,
    pub printed_number: Option<&'a str>,
    pub rotation: i32,
    pub storage_key: &'a str,
    pub clean_key: Option<&'a str>,
    pub rotation_unsure: bool,
    pub now: OffsetDateTime,
}

/// Writes the pages of one file. A page that exists keeps its id; pages past the end go.
pub async fn write_pages(
    tx: &mut Transaction<'_, Postgres>,
    import_id: Uuid,
    file_id: Uuid,
    pages: &[PageWrite<'_>],
) -> Result<(), sqlx::Error> {
    for page in pages {
        sqlx::query(
            "INSERT INTO import_pages (id, import_id, file_id, pdf_page, printed_number, rotation, \
             storage_key, clean_key, has_qr, rotation_unsure, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             ON CONFLICT (import_id, file_id, pdf_page) DO UPDATE SET printed_number = EXCLUDED.printed_number, \
             rotation = EXCLUDED.rotation, storage_key = EXCLUDED.storage_key, \
             clean_key = EXCLUDED.clean_key, has_qr = EXCLUDED.has_qr, \
             rotation_unsure = EXCLUDED.rotation_unsure, role = NULL",
        )
        .bind(page.id)
        .bind(page.import_id)
        .bind(page.file_id)
        .bind(page.pdf_page)
        .bind(page.printed_number)
        .bind(page.rotation)
        .bind(page.storage_key)
        .bind(page.clean_key)
        .bind(page.clean_key.is_some())
        .bind(page.rotation_unsure)
        .bind(page.now)
        .execute(&mut **tx)
        .await?;
    }
    let last = pages.iter().map(|page| page.pdf_page).max().unwrap_or(0);
    sqlx::query("DELETE FROM import_pages WHERE import_id = $1 AND file_id = $2 AND pdf_page > $3")
        .bind(import_id)
        .bind(file_id)
        .bind(last)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn set_role(
    pool: &PgPool,
    import_id: Uuid,
    file_id: Uuid,
    pdf_page: i32,
    role: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE import_pages SET role = $4 WHERE import_id = $1 AND file_id = $2 AND pdf_page = $3",
    )
    .bind(import_id)
    .bind(file_id)
    .bind(pdf_page)
    .bind(role)
    .execute(pool)
    .await?;
    Ok(())
}

/// The test that holds a section version made from this import, if any.
pub async fn test_of_import(
    pool: &PgPool,
    owner_id: Uuid,
    import_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT t.id FROM section_versions v \
         JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id \
         WHERE v.import_id = $1 AND t.owner_id = $2 AND t.deleted_at IS NULL \
         ORDER BY v.created_at, v.id LIMIT 1",
    )
    .bind(import_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
}

/// The draft of this import's Listening section, with whether the owner edited it.
pub async fn listening_draft(
    pool: &PgPool,
    owner_id: Uuid,
    import_id: Uuid,
) -> Result<Option<(Uuid, Uuid, bool)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT t.id, v.id, EXISTS (SELECT 1 FROM section_edit_log e WHERE e.section_version_id = v.id) \
         FROM section_versions v JOIN sections s ON s.id = v.section_id \
         JOIN tests t ON t.id = s.test_id \
         WHERE v.import_id = $1 AND v.state = 'draft' AND s.skill = 'listening' \
           AND t.owner_id = $2 AND t.deleted_at IS NULL \
         ORDER BY v.created_at, v.id LIMIT 1",
    )
    .bind(import_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
}

/// The video the import was made with: its part and id.
pub async fn embed_of_import(
    pool: &PgPool,
    import_id: Uuid,
) -> Result<Option<(i32, String)>, sqlx::Error> {
    let row: Option<(i32, Option<String>)> =
        sqlx::query_as("SELECT youtube_part, youtube_video_id FROM imports WHERE id = $1")
            .bind(import_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(part, id)| Some((part, id?))))
}
