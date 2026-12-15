//! Answers an AI proposes for a draft that has none (F01-R07). The job is not a step of the
//! flow: the draft is usable at once, the job runs in the background and its result is applied
//! only to what is still free. A late result, a failed job or a finished import never stops the
//! person from going on.

use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::db::{self, AskedStep, NewJobRow};
use super::jobs::Spec;
use super::{Driver, DriverError};
use crate::ai_media::ClientError;
use crate::domain::answer_suggest::{KIND, SCHEMA, SKILL, parse_output};
use crate::domain::flow::{ImportKind, Step};
use crate::store::Ctx;
use crate::store::imports::{ImportEnv, PROGRESSED_EVENT, emit};
use crate::store::suggest;

const PHASE: &str = "suggest";
const PER_PASS: i64 = 20;
const CODE_IMPORT_COMPLETED: &str = "IMPORT_COMPLETED";
const CODE_NEEDS_CHECK: &str = "NEEDS_CHECK";
const CODE_INTERNAL: &str = "INTERNAL";

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    import_id: Uuid,
    owner_id: Uuid,
    import_kind: String,
    import_state: String,
    attempt: i32,
    input_hash: Vec<u8>,
    scope: String,
    job_id: Option<Uuid>,
    state: String,
    code: Option<String>,
}

async fn pending(pool: &PgPool) -> Result<Vec<Pending>, sqlx::Error> {
    sqlx::query_as(
        "SELECT j.id, j.import_id, i.owner_id, i.kind AS import_kind, i.state AS import_state, \
                j.attempt, j.input_hash, j.scope, j.job_id, j.state, j.code \
         FROM import_jobs j JOIN imports i ON i.id = j.import_id \
         WHERE j.kind = $1 AND j.applied_at IS NULL AND j.state IN ('new', 'done', 'failed') \
           AND i.deleted_at IS NULL ORDER BY j.created_at, j.id LIMIT $2",
    )
    .bind(KIND)
    .bind(PER_PASS)
    .fetch_all(pool)
    .await
}

async fn settle_row(
    pool: &PgPool,
    row: Uuid,
    now: OffsetDateTime,
    failed_with: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE import_jobs SET applied_at = $2, \
            state = CASE WHEN $3::text IS NULL THEN state ELSE 'failed' END, \
            code = COALESCE($3, code), \
            finished_at = COALESCE(finished_at, $2) \
         WHERE id = $1 AND applied_at IS NULL",
    )
    .bind(row)
    .bind(now)
    .bind(failed_with)
    .execute(pool)
    .await?;
    Ok(())
}

impl Driver {
    /// Asks for the job when the draft has questions without an answer and a transcript to read.
    /// Called when `aligned` has written the draft; one job per revision of the draft.
    pub(super) async fn start_suggestion(
        &self,
        step: &AskedStep,
        version_id: Uuid,
    ) -> Result<(), DriverError> {
        let mut conn = self.pool.acquire().await?;
        if !suggest::worth_asking(&mut conn, version_id).await? {
            return Ok(());
        }
        let revision: i32 =
            sqlx::query_scalar("SELECT revision FROM section_versions WHERE id = $1")
                .bind(version_id)
                .fetch_one(&mut *conn)
                .await?;
        drop(conn);
        let scope = revision.to_string();
        db::insert_job_row(
            &self.pool,
            &NewJobRow {
                id: self.ids.next_id(),
                import_id: step.import_id,
                step: Step::Aligned,
                attempt: step.attempt,
                input_hash: &step.input_hash,
                phase: PHASE,
                scope: &scope,
                kind: KIND,
                now: self.clock.now(),
            },
        )
        .await?;
        self.ask_suggestion(step, &scope).await
    }

    async fn ask_suggestion(&self, step: &AskedStep, scope: &str) -> Result<(), DriverError> {
        let rows = db::job_rows(
            &self.pool,
            step.import_id,
            Step::Aligned,
            step.attempt,
            PHASE,
        )
        .await?;
        let Some(row) = rows
            .iter()
            .find(|row| row.scope == scope && row.state == "new")
        else {
            return Ok(());
        };
        let spec = Spec {
            scope: scope.to_owned(),
            kind: KIND,
            input: serde_json::json!({"import_id": step.import_id, "skill": SKILL}),
        };
        self.ask(step, PHASE, &spec, row).await
    }

    /// Reads the results of the suggestion jobs that ended and applies them; asks again for a job
    /// that could not be asked for. Looks at a few jobs per pass.
    pub(super) async fn apply_suggestions(&self) -> Result<(), DriverError> {
        for row in pending(&self.pool).await? {
            let mut conn = self.pool.acquire().await?;
            if !db::try_lock_import(&mut conn, row.import_id).await? {
                continue;
            }
            let result = self.apply_one(&row).await;
            if !matches!(db::unlock_import(&mut conn, row.import_id).await, Ok(true)) {
                drop(conn.detach());
            }
            if let Err(error) = result {
                tracing::warn!(import_id = %row.import_id, error = %error, "a suggestion could not be applied");
            }
        }
        Ok(())
    }

    async fn apply_one(&self, row: &Pending) -> Result<(), DriverError> {
        let now = self.clock.now();
        if row.import_state == "completed" {
            return Ok(settle_row(&self.pool, row.id, now, Some(CODE_IMPORT_COMPLETED)).await?);
        }
        match row.state.as_str() {
            "new" => {
                let Some(kind) = ImportKind::parse(&row.import_kind) else {
                    return Ok(());
                };
                let step = AskedStep {
                    import_id: row.import_id,
                    owner_id: row.owner_id,
                    kind,
                    step: Step::Aligned,
                    attempt: row.attempt,
                    input_hash: row.input_hash.clone(),
                };
                self.ask_suggestion(&step, &row.scope).await
            }
            "failed" => {
                tracing::warn!(import_id = %row.import_id, code = row.code.as_deref().unwrap_or(CODE_INTERNAL), "the job that proposes answers failed");
                Ok(settle_row(&self.pool, row.id, now, None).await?)
            }
            _ => self.apply_result(row).await,
        }
    }

    async fn apply_result(&self, row: &Pending) -> Result<(), DriverError> {
        let now = self.clock.now();
        let Some(job_id) = row.job_id else {
            return Ok(settle_row(&self.pool, row.id, now, Some(CODE_INTERNAL)).await?);
        };
        let result = match self.client.result(job_id, row.import_id).await {
            Ok(result) => result,
            Err(ClientError::Retryable) => return Ok(()),
            Err(ClientError::Permanent) => {
                return Ok(settle_row(&self.pool, row.id, now, Some(CODE_INTERNAL)).await?);
            }
        };
        let output: Option<&Value> = result.output.as_ref().filter(|_| result.schema == SCHEMA);
        let Some(output) = output else {
            return Ok(settle_row(&self.pool, row.id, now, Some(CODE_NEEDS_CHECK)).await?);
        };
        let proposals = parse_output(output);
        let Some((_, version_id, _)) =
            db::listening_draft(&self.pool, row.owner_id, row.import_id).await?
        else {
            return Ok(settle_row(&self.pool, row.id, now, Some(CODE_IMPORT_COMPLETED)).await?);
        };
        let ctx = Ctx {
            now,
            ids: self.ids.as_ref(),
        };
        let mut tx = self.pool.begin().await?;
        let claimed = sqlx::query(
            "UPDATE import_jobs SET applied_at = $2 WHERE id = $1 AND applied_at IS NULL",
        )
        .bind(row.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        if claimed.rows_affected() != 1 {
            return Ok(());
        }
        let applied = suggest::apply(&mut tx, ctx, version_id, &proposals).await?;
        if applied.answers > 0 {
            sqlx::query(
                "UPDATE imports SET revision = revision + 1, updated_at = $2 WHERE id = $1",
            )
            .bind(row.import_id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            emit(
                &mut tx,
                ImportEnv {
                    ctx,
                    outbox: &self.outbox,
                },
                row.owner_id,
                PROGRESSED_EVENT,
                serde_json::json!({
                    "import_id": row.import_id,
                    "step": Step::Aligned.as_str(),
                    "status": "done",
                    "progress": 100,
                }),
            )
            .await
            .map_err(|error| DriverError::Import(error.into()))?;
        }
        tx.commit().await?;
        tracing::info!(import_id = %row.import_id, answers = applied.answers, dropped = applied.dropped, "answers proposed by the model were applied");
        Ok(())
    }
}
