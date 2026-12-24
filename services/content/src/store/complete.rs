//! Finishing an import: the draft sections of the current test are locked, the test becomes
//! complete and one event says so, all in one transaction.

use common::events::EnqueueError;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::imports::{ImportEnv, emit};
use super::reviews;
use super::sections::current_test;
use super::tree::{SaveError, load_section_version, lock_version};
use crate::domain::preview::warnings;
use crate::domain::review::Visibility;
use crate::domain::tree::Skill;

pub const COMPLETED_EVENT: &str = "content.test.completed.v1";

#[derive(Debug, thiserror::Error)]
pub enum CompleteError {
    #[error("not found")]
    NotFound,
    #[error("the import has no draft yet")]
    NotReady,
    #[error("the warnings are not confirmed")]
    WarningsNotConfirmed,
    #[error("the test may not be shared")]
    CopyrightBlocked,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("cannot write the event: {0}")]
    Event(#[from] EnqueueError),
}

impl From<SaveError> for CompleteError {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::Database(error) => Self::Database(error),
            SaveError::NotFound | SaveError::VersionLocked | SaveError::Invalid(_) => {
                Self::NotFound
            }
        }
    }
}

/// Answers whether the import is the owner's and not in the trash.
pub async fn ensure_owned(
    pool: &PgPool,
    owner: Uuid,
    import_id: Uuid,
) -> Result<(), CompleteError> {
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM imports WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL)",
    )
    .bind(import_id)
    .bind(owner)
    .fetch_one(pool)
    .await?;
    if owned {
        Ok(())
    } else {
        Err(CompleteError::NotFound)
    }
}

/// Finishes the current test of the import and returns its id. When no draft is left the tests
/// finished from this import are returned and nothing is written. `reader` reads the locked
/// drafts: nobody else can change a row this transaction holds.
pub async fn complete(
    tx: &mut Transaction<'_, Postgres>,
    reader: &PgPool,
    env: ImportEnv<'_>,
    owner: Uuid,
    import_id: Uuid,
    visibility: Visibility,
    confirm_warnings: bool,
) -> Result<Vec<Uuid>, CompleteError> {
    let locked: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM imports WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(import_id)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?;
    locked.ok_or(CompleteError::NotFound)?;
    let Some(test_id) = current_test(tx, owner, import_id).await? else {
        let finished = finished_tests(tx, owner, import_id).await?;
        return if finished.is_empty() {
            Err(CompleteError::NotReady)
        } else {
            Ok(finished)
        };
    };
    let drafts = lock_drafts(tx, test_id, import_id).await?;
    for (version_id, skill) in &drafts {
        let tree = load_section_version(reader, owner, *version_id)
            .await?
            .ok_or(CompleteError::NotFound)?;
        let blocking = warnings(*skill, &tree.content)
            .iter()
            .any(|warning| warning.blocks_completion());
        if blocking && !confirm_warnings {
            return Err(CompleteError::WarningsNotConfirmed);
        }
    }
    let rejected: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM import_files WHERE import_id = $1 AND rejected_at IS NOT NULL)",
    )
    .bind(import_id)
    .fetch_one(&mut **tx)
    .await?;
    if rejected && !confirm_warnings {
        return Err(CompleteError::WarningsNotConfirmed);
    }
    let is_offered = visibility == Visibility::Contribute;
    if is_offered && reviews::copyright_blocked(tx, test_id).await? {
        return Err(CompleteError::CopyrightBlocked);
    }
    for (version_id, _) in &drafts {
        lock_version(tx, env.ctx, owner, *version_id).await?;
    }
    for (version_id, skill) in &drafts {
        if *skill == Skill::Listening {
            super::classify::enqueue(tx, env.ctx, owner, test_id, *version_id).await?;
        }
    }
    let source_label: String = sqlx::query_scalar(
        "UPDATE tests SET state = 'complete', visibility = $3, updated_at = $4 \
         WHERE id = $1 AND owner_id = $2 RETURNING source_kind",
    )
    .bind(test_id)
    .bind(owner)
    .bind(visibility.as_str())
    .bind(env.ctx.now)
    .fetch_one(&mut **tx)
    .await?;
    if is_offered {
        reviews::open_contribution(tx, env.ctx, owner, test_id).await?;
    }
    sqlx::query(
        "INSERT INTO test_originals (test_id, skill, position, file_id, pdf_page, printed_number) \
         SELECT $2, p.role, row_number() OVER (PARTITION BY p.role ORDER BY f.slot, p.pdf_page), \
                p.file_id, p.pdf_page, p.printed_number \
         FROM import_pages p \
         JOIN import_files f ON f.import_id = p.import_id AND f.file_id = p.file_id \
         WHERE p.import_id = $1 AND f.rejected_at IS NULL \
           AND p.role IN ('reading', 'writing', 'speaking') \
         ON CONFLICT DO NOTHING",
    )
    .bind(import_id)
    .bind(test_id)
    .execute(&mut **tx)
    .await?;
    let another_draft: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM section_versions v \
         JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id \
         WHERE v.import_id = $1 AND v.state = 'draft' AND t.owner_id = $2 AND t.deleted_at IS NULL)",
    )
    .bind(import_id)
    .bind(owner)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE imports SET state = CASE WHEN $2 THEN state ELSE 'completed' END, \
         revision = revision + 1, updated_at = $3 WHERE id = $1",
    )
    .bind(import_id)
    .bind(another_draft)
    .bind(env.ctx.now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE import_jobs SET state = 'failed', code = 'IMPORT_COMPLETED', applied_at = $3, \
         finished_at = COALESCE(finished_at, $3) \
         WHERE import_id = $1 AND kind = $2 AND applied_at IS NULL",
    )
    .bind(import_id)
    .bind(crate::domain::answer_suggest::KIND)
    .bind(env.ctx.now)
    .execute(&mut **tx)
    .await?;
    let skills: Vec<&str> = drafts.iter().map(|(_, skill)| skill.as_str()).collect();
    let first_version = drafts.first().map(|(version_id, _)| *version_id);
    emit(
        tx,
        env,
        owner,
        COMPLETED_EVENT,
        json!({
            "test_id": test_id,
            "version_id": first_version,
            "skills": skills,
            "source_label": source_label,
            "visibility": visibility.as_str(),
        }),
    )
    .await?;
    Ok(vec![test_id])
}

/// The draft versions of the test that came from this import, locked, in skill order.
async fn lock_drafts(
    tx: &mut Transaction<'_, Postgres>,
    test_id: Uuid,
    import_id: Uuid,
) -> Result<Vec<(Uuid, Skill)>, sqlx::Error> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT v.id, s.skill FROM section_versions v JOIN sections s ON s.id = v.section_id \
         WHERE s.test_id = $1 AND v.import_id = $2 AND v.state = 'draft' FOR UPDATE OF v",
    )
    .bind(test_id)
    .bind(import_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut drafts: Vec<(Uuid, Skill)> = rows
        .into_iter()
        .filter_map(|(id, skill)| Some((id, Skill::parse(&skill)?)))
        .collect();
    drafts.sort_by_key(|(_, skill)| *skill);
    Ok(drafts)
}

async fn finished_tests(
    tx: &mut Transaction<'_, Postgres>,
    owner: Uuid,
    import_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let rows: Vec<(Uuid, Option<i32>, time::OffsetDateTime)> = sqlx::query_as(
        "SELECT DISTINCT t.id, t.number, t.created_at FROM section_versions v \
         JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id \
         WHERE v.import_id = $1 AND v.state = 'complete' AND t.owner_id = $2 \
           AND t.deleted_at IS NULL \
         ORDER BY t.number NULLS FIRST, t.created_at, t.id",
    )
    .bind(import_id)
    .bind(owner)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(|(id, _, _)| id).collect())
}
