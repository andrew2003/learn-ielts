//! Changes of the review queue: offering a test, claiming and deciding an item, taking a shared
//! test down and opening it again. Every change that touches a test locks the `tests` row first
//! and `review_items` after it, never the other way round.

use common::events::EnqueueError;
use serde_json::json;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use super::imports::{ImportEnv, emit};
use crate::domain::review::{
    CLAIM_TTL, CONTRIBUTION_PRIORITY, ItemKind, TargetType, Verdict, names_publisher,
};

pub const REVIEWED_EVENT: &str = "content.contribution.reviewed.v1";
pub const WITHDRAWN_EVENT: &str = "content.test.withdrawn.v1";
pub const RESTORED_EVENT: &str = "content.test.restored.v1";
const COMPLAINT: &str = "complaint";

/// One line of the append-only history.
pub(super) struct Entry<'a> {
    pub item_id: Option<Uuid>,
    pub test_id: Uuid,
    pub action: &'a str,
    pub actor: Uuid,
    pub note: Option<&'a str>,
}

pub(super) async fn log(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    entry: Entry<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO review_log (at, item_id, test_id, action, actor, note) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(now)
    .bind(entry.item_id)
    .bind(entry.test_id)
    .bind(entry.action)
    .bind(entry.actor)
    .bind(entry.note)
    .execute(conn)
    .await?;
    Ok(())
}

/// Whether the test may not be shared (F01-R19): it comes from a book, is marked official, or a
/// publisher is named in its title, its book's title or a file name of its imports.
pub async fn copyright_blocked(
    conn: &mut PgConnection,
    test_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let (source_kind, title, set_title): (String, String, Option<String>) = sqlx::query_as(
        "SELECT t.source_kind, t.title, ts.title FROM tests t \
         LEFT JOIN test_sets ts ON ts.id = t.test_set_id WHERE t.id = $1",
    )
    .bind(test_id)
    .fetch_one(&mut *conn)
    .await?;
    if source_kind == "official"
        || names_publisher(&title)
        || set_title.as_deref().is_some_and(names_publisher)
    {
        return Ok(true);
    }
    let files: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT i.kind, f.original_name FROM imports i \
         LEFT JOIN import_files l ON l.import_id = i.id \
         LEFT JOIN files f ON f.id = l.file_id \
         WHERE i.id IN (SELECT v.import_id FROM section_versions v \
                        JOIN sections s ON s.id = v.section_id WHERE s.test_id = $1)",
    )
    .bind(test_id)
    .fetch_all(conn)
    .await?;
    Ok(files
        .iter()
        .any(|(kind, name)| kind == "book" || name.as_deref().is_some_and(names_publisher)))
}

/// Puts the test in the queue unless it already waits there.
pub(super) async fn open_contribution(
    conn: &mut PgConnection,
    ctx: Ctx<'_>,
    owner: Uuid,
    test_id: Uuid,
) -> Result<(), sqlx::Error> {
    let opened: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO review_items (id, kind, test_id, target_type, target_id, priority, \
             contributor_id, created_at, updated_at) \
         VALUES ($1, 'contribution', $2, 'test', $2, $3, $4, $5, $5) \
         ON CONFLICT (kind, target_id) WHERE state = 'open' DO NOTHING RETURNING id",
    )
    .bind(ctx.ids.next_id())
    .bind(test_id)
    .bind(CONTRIBUTION_PRIORITY)
    .bind(owner)
    .bind(ctx.now)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(item_id) = opened {
        let entry = Entry {
            item_id: Some(item_id),
            test_id,
            action: "contribute",
            actor: owner,
            note: None,
        };
        log(conn, ctx.now, entry).await?;
    }
    Ok(())
}

/// Closes every open item of a test that stops being offered or shared: no moderator may see a
/// private test.
pub(super) async fn cancel_open(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    actor: Uuid,
    test_id: Uuid,
) -> Result<(), sqlx::Error> {
    let cancelled: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE review_items SET state = 'cancelled', updated_at = $2 \
         WHERE test_id = $1 AND state = 'open' RETURNING id",
    )
    .bind(test_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    for item_id in cancelled {
        let entry = Entry {
            item_id: Some(item_id),
            test_id,
            action: "cancel",
            actor,
            note: None,
        };
        log(conn, now, entry).await?;
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum ClaimError {
    #[error("not found")]
    NotFound,
    #[error("another moderator holds the item")]
    AlreadyClaimed,
    #[error("the item is closed")]
    AlreadyDecided,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Takes or renews the claim of an open item and returns when it ends.
pub async fn claim(
    pool: &PgPool,
    now: OffsetDateTime,
    moderator: Uuid,
    item_id: Uuid,
) -> Result<OffsetDateTime, ClaimError> {
    let mut tx = pool.begin().await?;
    let claimed: Option<(Uuid, OffsetDateTime)> = sqlx::query_as(
        "UPDATE review_items SET claimed_by = $2, claimed_until = $3, updated_at = $4 \
         WHERE id = $1 AND state = 'open' \
           AND (claimed_by IS NULL OR claimed_by = $2 OR claimed_until <= $4) \
         RETURNING test_id, claimed_until",
    )
    .bind(item_id)
    .bind(moderator)
    .bind(now + CLAIM_TTL)
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((test_id, until)) = claimed else {
        let state: Option<String> =
            sqlx::query_scalar("SELECT state FROM review_items WHERE id = $1")
                .bind(item_id)
                .fetch_optional(&mut *tx)
                .await?;
        return Err(match state.as_deref() {
            None => ClaimError::NotFound,
            Some("open") => ClaimError::AlreadyClaimed,
            Some(_) => ClaimError::AlreadyDecided,
        });
    };
    let entry = Entry {
        item_id: Some(item_id),
        test_id,
        action: "claim",
        actor: moderator,
        note: None,
    };
    log(&mut tx, now, entry).await?;
    tx.commit().await?;
    Ok(until)
}

#[derive(Debug, thiserror::Error)]
pub enum DecideError {
    #[error("not found")]
    NotFound,
    #[error("the item is closed")]
    AlreadyDecided,
    #[error("the caller does not hold the claim")]
    NotClaimed,
    #[error("a report cannot be returned")]
    ReturnNotAllowed,
    #[error("the versions the caller read are not given")]
    VersionsRequired,
    #[error("the test has other versions now")]
    ContentChanged,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("cannot write the event: {0}")]
    Event(#[from] EnqueueError),
}

#[derive(Debug, Clone, Copy)]
pub struct Decision<'a> {
    pub moderator: Uuid,
    pub item_id: Uuid,
    pub verdict: Verdict,
    pub reason: Option<&'a str>,
    pub seen_version_ids: Option<&'a [Uuid]>,
}

#[derive(sqlx::FromRow)]
struct LockedItem {
    kind: String,
    state: String,
    claimed_by: Option<Uuid>,
    claimed_until: Option<OffsetDateTime>,
    contributor_id: Option<Uuid>,
}

/// The newest finished version of every section of the test, as `(section, skill, version)` in
/// the order listening, reading, writing, speaking.
pub(super) async fn latest_versions(
    conn: &mut PgConnection,
    test_id: Uuid,
) -> Result<Vec<(Uuid, String, Uuid)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT n.section_id, n.skill, n.version_id FROM ( \
             SELECT DISTINCT ON (s.id) s.id AS section_id, s.skill, v.id AS version_id \
             FROM sections s JOIN section_versions v ON v.section_id = s.id \
             WHERE s.test_id = $1 AND v.state = 'complete' \
             ORDER BY s.id, v.number DESC) n \
         ORDER BY array_position(ARRAY['listening', 'reading', 'writing', 'speaking'], n.skill)",
    )
    .bind(test_id)
    .fetch_all(conn)
    .await
}

/// Records the decision of the moderator who holds the claim, in the caller's transaction.
pub async fn decide(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    decision: Decision<'_>,
) -> Result<(ItemKind, Uuid), DecideError> {
    let now = env.ctx.now;
    let test_id: Uuid = sqlx::query_scalar("SELECT test_id FROM review_items WHERE id = $1")
        .bind(decision.item_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DecideError::NotFound)?;
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM tests WHERE id = $1 FOR UPDATE")
        .bind(test_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DecideError::NotFound)?;
    let item: LockedItem = sqlx::query_as(
        "SELECT kind, state, claimed_by, claimed_until, contributor_id FROM review_items \
         WHERE id = $1 FOR UPDATE",
    )
    .bind(decision.item_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(DecideError::NotFound)?;
    if item.state != "open" {
        return Err(DecideError::AlreadyDecided);
    }
    let holds_claim = item.claimed_by == Some(decision.moderator)
        && item.claimed_until.is_some_and(|until| until > now);
    if !holds_claim {
        return Err(DecideError::NotClaimed);
    }
    let kind = ItemKind::parse(&item.kind).ok_or(DecideError::NotFound)?;
    match kind {
        ItemKind::Report if decision.verdict == Verdict::Return => {
            return Err(DecideError::ReturnNotAllowed);
        }
        ItemKind::Report => {}
        ItemKind::Contribution => {
            let seen = decision
                .seen_version_ids
                .ok_or(DecideError::VersionsRequired)?;
            let mut seen = seen.to_vec();
            seen.sort_unstable();
            let mut latest: Vec<Uuid> = latest_versions(tx, test_id)
                .await?
                .into_iter()
                .map(|(_, _, version)| version)
                .collect();
            latest.sort_unstable();
            if seen != latest {
                return Err(DecideError::ContentChanged);
            }
        }
    }
    sqlx::query(
        "UPDATE review_items SET state = $2, decided_by = $3, decided_at = $4, reason = $5, \
             updated_at = $4 WHERE id = $1",
    )
    .bind(decision.item_id)
    .bind(decision.verdict.state())
    .bind(decision.moderator)
    .bind(now)
    .bind(decision.reason)
    .execute(&mut **tx)
    .await?;
    let entry = Entry {
        item_id: Some(decision.item_id),
        test_id,
        action: decision.verdict.state(),
        actor: decision.moderator,
        note: decision.reason,
    };
    log(tx, now, entry).await?;
    if kind == ItemKind::Report {
        return Ok((kind, test_id));
    }
    if decision.verdict == Verdict::Approve {
        sqlx::query("UPDATE tests SET shared_at = $2, updated_at = $2 WHERE id = $1")
            .bind(test_id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
    } else {
        sqlx::query(
            "UPDATE tests SET visibility = 'private', shared_at = NULL, updated_at = $2 \
             WHERE id = $1",
        )
        .bind(test_id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        cancel_open(tx, now, decision.moderator, test_id).await?;
    }
    let contributor = item.contributor_id.unwrap_or(owner);
    emit(
        tx,
        env,
        contributor,
        REVIEWED_EVENT,
        json!({
            "contribution_id": decision.item_id,
            "contributor_id": contributor,
            "target_type": TargetType::Test.as_str(),
            "target_id": test_id,
            "decision": decision.verdict.as_str(),
        }),
    )
    .await?;
    Ok((kind, test_id))
}

#[derive(Debug, thiserror::Error)]
pub enum TakedownError {
    #[error("not found")]
    NotFound,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("cannot write the event: {0}")]
    Event(#[from] EnqueueError),
}

#[derive(sqlx::FromRow)]
struct Sharing {
    owner_id: Uuid,
    is_shared: bool,
    is_withdrawn: bool,
}

async fn lock_sharing(
    tx: &mut Transaction<'_, Postgres>,
    test_id: Uuid,
) -> Result<Sharing, TakedownError> {
    sqlx::query_as(
        "SELECT owner_id, shared_at IS NOT NULL AS is_shared, \
                withdrawn_at IS NOT NULL AS is_withdrawn \
         FROM tests WHERE id = $1 AND state = 'complete' AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(test_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(TakedownError::NotFound)
}

async fn complete_versions(
    conn: &mut PgConnection,
    test_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT v.id FROM section_versions v JOIN sections s ON s.id = v.section_id \
         WHERE s.test_id = $1 AND v.state = 'complete' ORDER BY v.id",
    )
    .bind(test_id)
    .fetch_all(conn)
    .await
}

/// Hides a shared test from everybody, its owner included. A second call changes nothing.
pub async fn take_down(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    moderator: Uuid,
    test_id: Uuid,
    reason: &str,
) -> Result<bool, TakedownError> {
    let test = lock_sharing(tx, test_id).await?;
    if !test.is_shared {
        return Err(TakedownError::NotFound);
    }
    if test.is_withdrawn {
        return Ok(false);
    }
    sqlx::query("UPDATE tests SET withdrawn_at = $2, updated_at = $2 WHERE id = $1")
        .bind(test_id)
        .bind(env.ctx.now)
        .execute(&mut **tx)
        .await?;
    let entry = Entry {
        item_id: None,
        test_id,
        action: "takedown",
        actor: moderator,
        note: Some(reason),
    };
    log(tx, env.ctx.now, entry).await?;
    let version_ids = complete_versions(tx, test_id).await?;
    emit(
        tx,
        env,
        test.owner_id,
        WITHDRAWN_EVENT,
        json!({"test_id": test_id, "version_ids": version_ids, "reason_code": COMPLAINT}),
    )
    .await?;
    Ok(true)
}

/// Opens a withdrawn test again, also when it stopped being shared meanwhile: otherwise its
/// owner could never read it again.
pub async fn reinstate(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    moderator: Uuid,
    test_id: Uuid,
) -> Result<bool, TakedownError> {
    let test = lock_sharing(tx, test_id).await?;
    if !test.is_withdrawn {
        return if test.is_shared {
            Ok(false)
        } else {
            Err(TakedownError::NotFound)
        };
    }
    sqlx::query("UPDATE tests SET withdrawn_at = NULL, updated_at = $2 WHERE id = $1")
        .bind(test_id)
        .bind(env.ctx.now)
        .execute(&mut **tx)
        .await?;
    let entry = Entry {
        item_id: None,
        test_id,
        action: "reinstate",
        actor: moderator,
        note: None,
    };
    log(tx, env.ctx.now, entry).await?;
    let version_ids = complete_versions(tx, test_id).await?;
    emit(
        tx,
        env,
        test.owner_id,
        RESTORED_EVENT,
        json!({"test_id": test_id, "version_ids": version_ids}),
    )
    .await?;
    Ok(true)
}
