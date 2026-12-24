//! Fault reports of shared tests (F14-R01). One open queue item per target gathers them.

use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use super::reviews::{Entry, log};
use crate::domain::review::{
    REPORT_LIMIT, REPORT_PRIORITY, REPORT_WINDOW, ReportReason, TargetType, report_priority,
};

#[derive(Debug, Clone, PartialEq)]
pub struct NewReport {
    pub target_type: TargetType,
    pub target_id: Uuid,
    pub reason: ReportReason,
    pub detail: Option<String>,
    pub suggested_accepted: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    Created(Uuid),
    /// The same person already has this reason open on this target.
    Existing(Uuid),
}

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("not found")]
    NotFound,
    #[error("the caller's own test is not shared")]
    NotShared,
    #[error("too many reports")]
    LimitReached { retry_after_secs: u64 },
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(sqlx::FromRow)]
struct Target {
    owner_id: Uuid,
    is_shared: bool,
    is_withdrawn: bool,
}

/// The test the target belongs to, when the caller may report it. Locks the test row.
async fn reportable_test(
    conn: &mut PgConnection,
    reporter: Uuid,
    report: &NewReport,
) -> Result<Uuid, ReportError> {
    let test_id = match report.target_type {
        TargetType::Test => report.target_id,
        TargetType::Question => sqlx::query_scalar(
            "SELECT s.test_id FROM questions q \
             JOIN section_versions v ON v.id = q.section_version_id AND v.state = 'complete' \
             JOIN sections s ON s.id = v.section_id WHERE q.id = $1",
        )
        .bind(report.target_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ReportError::NotFound)?,
    };
    let test: Target = sqlx::query_as(
        "SELECT owner_id, shared_at IS NOT NULL AS is_shared, \
                withdrawn_at IS NOT NULL AS is_withdrawn \
         FROM tests WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(test_id)
    .fetch_optional(conn)
    .await?
    .ok_or(ReportError::NotFound)?;
    if !test.is_shared {
        return Err(if test.owner_id == reporter {
            ReportError::NotShared
        } else {
            ReportError::NotFound
        });
    }
    if test.is_withdrawn {
        return Err(ReportError::NotFound);
    }
    Ok(test_id)
}

async fn check_limit(
    conn: &mut PgConnection,
    reporter: Uuid,
    now: OffsetDateTime,
) -> Result<(), ReportError> {
    let (sent, oldest): (i64, Option<OffsetDateTime>) = sqlx::query_as(
        "SELECT count(*), min(created_at) FROM content_reports \
         WHERE reporter_id = $1 AND created_at > $2",
    )
    .bind(reporter)
    .bind(now - REPORT_WINDOW)
    .fetch_one(conn)
    .await?;
    match oldest {
        Some(oldest) if sent >= REPORT_LIMIT => {
            let wait = (oldest + REPORT_WINDOW - now).whole_seconds().max(0);
            Err(ReportError::LimitReached {
                retry_after_secs: wait.unsigned_abs() + 1,
            })
        }
        _ => Ok(()),
    }
}

/// The open item of the target, made when there is none. The test row is locked, so no second
/// item can be made meanwhile.
async fn open_item(
    conn: &mut PgConnection,
    ctx: Ctx<'_>,
    test_id: Uuid,
    report: &NewReport,
) -> Result<Uuid, sqlx::Error> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM review_items \
         WHERE kind = 'report' AND target_id = $1 AND state = 'open' FOR UPDATE",
    )
    .bind(report.target_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = found {
        return Ok(id);
    }
    sqlx::query_scalar(
        "INSERT INTO review_items (id, kind, test_id, target_type, target_id, priority, \
             created_at, updated_at) \
         VALUES ($1, 'report', $2, $3, $4, $5, $6, $6) RETURNING id",
    )
    .bind(ctx.ids.next_id())
    .bind(test_id)
    .bind(report.target_type.as_str())
    .bind(report.target_id)
    .bind(REPORT_PRIORITY)
    .bind(ctx.now)
    .fetch_one(conn)
    .await
}

async fn rank(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    item_id: Uuid,
    target: TargetType,
) -> Result<(), sqlx::Error> {
    let (has_copyright, people): (bool, i64) = sqlx::query_as(
        "SELECT bool_or(reason = 'copyright'), count(DISTINCT reporter_id) \
         FROM content_reports WHERE item_id = $1",
    )
    .bind(item_id)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query("UPDATE review_items SET priority = $2, updated_at = $3 WHERE id = $1")
        .bind(item_id)
        .bind(report_priority(has_copyright, target, people))
        .bind(now)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn create(
    pool: &PgPool,
    ctx: Ctx<'_>,
    reporter: Uuid,
    report: &NewReport,
) -> Result<Reported, ReportError> {
    let mut tx = pool.begin().await?;
    // One report of a person at a time, so two calls cannot both pass the limit.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("content-report:{reporter}"))
        .execute(&mut *tx)
        .await?;
    let test_id = reportable_test(&mut tx, reporter, report).await?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM content_reports r JOIN review_items i ON i.id = r.item_id \
         WHERE i.kind = 'report' AND i.target_id = $1 AND i.state = 'open' \
           AND r.reporter_id = $2 AND r.reason = $3",
    )
    .bind(report.target_id)
    .bind(reporter)
    .bind(report.reason.as_str())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = existing {
        return Ok(Reported::Existing(id));
    }
    check_limit(&mut tx, reporter, ctx.now).await?;
    let item_id = open_item(&mut tx, ctx, test_id, report).await?;
    let report_id = ctx.ids.next_id();
    sqlx::query(
        "INSERT INTO content_reports (id, item_id, reporter_id, reason, detail, suggested, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(report_id)
    .bind(item_id)
    .bind(reporter)
    .bind(report.reason.as_str())
    .bind(report.detail.as_deref())
    .bind(report.suggested_accepted.as_ref().map(|list| Value::from(list.clone())))
    .bind(ctx.now)
    .execute(&mut *tx)
    .await?;
    rank(&mut tx, ctx.now, item_id, report.target_type).await?;
    let entry = Entry {
        item_id: Some(item_id),
        test_id,
        action: "report",
        actor: reporter,
        note: None,
    };
    log(&mut tx, ctx.now, entry).await?;
    tx.commit().await?;
    Ok(Reported::Created(report_id))
}
