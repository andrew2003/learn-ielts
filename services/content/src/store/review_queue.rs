//! What a moderator reads. A moderator may see only a test that its owner offers for review or
//! that is shared; `reviewable!` is the one place that says so. No reporter id is ever read.

use serde_json::Value;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::reviews::latest_versions;
use crate::domain::review::{ItemKind, MAX_SHOWN_REPORTS};

/// An open item of a test that a moderator may see. `i` is the item, `t` its test.
macro_rules! reviewable {
    () => {
        "i.state = 'open' AND t.deleted_at IS NULL \
         AND ((i.kind = 'contribution' AND t.visibility = 'contribute') \
              OR (i.kind = 'report' AND t.shared_at IS NOT NULL))"
    };
}

macro_rules! item_columns {
    () => {
        "SELECT i.id, i.kind, i.priority, i.test_id, t.title AS test_title, t.owner_id, \
                i.target_type, i.target_id, i.claimed_by, i.claimed_until, i.created_at, \
                (SELECT count(*) FROM content_reports r WHERE r.item_id = i.id) AS report_count, \
                ARRAY(SELECT DISTINCT r.reason FROM content_reports r WHERE r.item_id = i.id \
                      ORDER BY r.reason) AS reasons \
         FROM review_items i JOIN tests t ON t.id = i.test_id WHERE "
    };
}

#[derive(Debug, Clone, FromRow)]
pub struct ItemRow {
    pub id: Uuid,
    pub kind: String,
    pub priority: i16,
    pub test_id: Uuid,
    pub test_title: String,
    /// The owner of the test, used to read its content. Never shown.
    pub owner_id: Uuid,
    pub target_type: String,
    pub target_id: Uuid,
    pub claimed_by: Option<Uuid>,
    pub claimed_until: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    pub report_count: i64,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ReportRow {
    pub reason: String,
    pub detail: Option<String>,
    pub suggested: Option<Value>,
    pub created_at: OffsetDateTime,
}

/// The place of the last item of the page before: `(priority, created_at, id)`.
pub type Position = (i16, OffsetDateTime, Uuid);

/// The open items in queue order, one more than `limit` to know whether there is a next page.
pub async fn list(
    pool: &PgPool,
    kind: Option<ItemKind>,
    limit: i64,
    after: Option<Position>,
) -> Result<Vec<ItemRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        item_columns!(),
        reviewable!(),
        " AND ($1::text IS NULL OR i.kind = $1) \
           AND ($2::smallint IS NULL OR (i.priority, i.created_at, i.id) > ($2, $3, $4)) \
         ORDER BY i.priority, i.created_at, i.id LIMIT $5"
    ))
    .bind(kind.map(ItemKind::as_str))
    .bind(after.map(|(priority, _, _)| priority))
    .bind(after.map(|(_, at, _)| at))
    .bind(after.map(|(_, _, id)| id))
    .bind(limit + 1)
    .fetch_all(pool)
    .await
}

pub async fn get(pool: &PgPool, item_id: Uuid) -> Result<Option<ItemRow>, sqlx::Error> {
    sqlx::query_as(concat!(item_columns!(), reviewable!(), " AND i.id = $1"))
        .bind(item_id)
        .fetch_optional(pool)
        .await
}

pub async fn reports(pool: &PgPool, item_id: Uuid) -> Result<Vec<ReportRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT reason, detail, suggested, created_at FROM content_reports \
         WHERE item_id = $1 ORDER BY created_at, id LIMIT $2",
    )
    .bind(item_id)
    .bind(MAX_SHOWN_REPORTS)
    .fetch_all(pool)
    .await
}

/// `(section, skill, version)` of the newest finished version of every section.
pub async fn sections(
    pool: &PgPool,
    test_id: Uuid,
) -> Result<Vec<(Uuid, String, Uuid)>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    latest_versions(&mut conn, test_id).await
}

/// The audio files the versions play, as `(part, position, storage key)`.
pub async fn audio(
    pool: &PgPool,
    owner: Uuid,
    version_ids: &[Uuid],
) -> Result<Vec<(i32, i32, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.part, a.position, f.storage_key FROM section_audio a \
         JOIN files f ON f.id = a.file_id \
         WHERE a.section_version_id = ANY($1) AND f.owner_id = $2 AND f.deleted_at IS NULL \
         ORDER BY a.part, a.position",
    )
    .bind(version_ids)
    .bind(owner)
    .fetch_all(pool)
    .await
}

/// The storage keys of the page images of the test's imports, in reading order.
pub async fn pages(pool: &PgPool, owner: Uuid, test_id: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT p.storage_key FROM import_pages p \
         JOIN imports i ON i.id = p.import_id \
         JOIN import_files l ON l.import_id = p.import_id AND l.file_id = p.file_id \
         WHERE i.owner_id = $1 AND i.deleted_at IS NULL AND l.rejected_at IS NULL \
           AND i.id IN (SELECT v.import_id FROM section_versions v \
                        JOIN sections s ON s.id = v.section_id WHERE s.test_id = $2) \
         ORDER BY i.created_at, i.id, l.slot, p.pdf_page",
    )
    .bind(owner)
    .bind(test_id)
    .fetch_all(pool)
    .await
}
