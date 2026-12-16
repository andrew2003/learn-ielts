//! Classification of a finished Listening test (F01-R10). The job is not a step of an import: it
//! is asked after "Hoàn thành", polled and applied once. A job that does not answer in time, an
//! answer of the wrong shape or an ask that ai-media refuses ends the row as failed and the test
//! shows `needs_check`; no label is ever invented. A label of a person is never changed: only
//! `ai` rows are written.

use super::{Driver, DriverError};
use crate::ai_media::{ClientError, NewJob};
use crate::domain::classify::{
    CODE_INTERNAL, CODE_NEEDS_CHECK, CODE_TIMEOUT, KIND, RESOURCE, SCHEMA, SKILL, dedupe_key,
    idempotency_key,
};
use crate::domain::labels::{needs_check_paths, plan_classification};
use crate::store::Ctx;
use crate::store::classify::{self, OpenJob};

const PER_PASS: i64 = 20;

impl Driver {
    /// Looks at a few rows per pass: asks for the new ones, reads the result of the waiting ones.
    pub(super) async fn apply_classifications(&self) -> Result<(), DriverError> {
        for row in classify::open_jobs(&self.pool, PER_PASS).await? {
            if let Err(error) = self.classify_one(&row).await {
                tracing::warn!(version_id = %row.version_id, error = %error, "a classification could not be looked at");
            }
        }
        Ok(())
    }

    async fn classify_one(&self, row: &OpenJob) -> Result<(), DriverError> {
        match (row.state.as_str(), row.job_id) {
            ("new", _) => self.ask_classification(row).await,
            ("waiting", Some(job_id)) => self.read_classification(row, job_id).await,
            _ => Ok(classify::fail(&self.pool, row.id, CODE_INTERNAL, self.clock.now()).await?),
        }
    }

    async fn ask_classification(&self, row: &OpenJob) -> Result<(), DriverError> {
        let job = NewJob {
            kind: KIND.to_owned(),
            user_id: row.owner_id,
            resource_type: RESOURCE.to_owned(),
            resource_id: row.version_id,
            dedupe_key: dedupe_key(row.version_id),
            idempotency_key: idempotency_key(row.id),
            input: serde_json::json!({"version_id": row.version_id, "skill": SKILL}),
        };
        match self.client.create_job(&job).await {
            Ok(job_id) => {
                classify::mark_waiting(&self.pool, row.id, job_id, self.clock.now()).await?;
            }
            Err(ClientError::Retryable) => {
                tracing::warn!(version_id = %row.version_id, "ai-media cannot take the classification now");
            }
            Err(ClientError::Permanent) => {
                tracing::warn!(version_id = %row.version_id, "ai-media refused the classification");
                classify::fail(&self.pool, row.id, CODE_INTERNAL, self.clock.now()).await?;
            }
        }
        Ok(())
    }

    async fn read_classification(
        &self,
        row: &OpenJob,
        job_id: uuid::Uuid,
    ) -> Result<(), DriverError> {
        let now = self.clock.now();
        let result = match self.client.result(job_id, row.test_id).await {
            Ok(result) => result,
            Err(ClientError::Retryable) => {
                let late = row.asked_at.is_some_and(|at| at <= now - self.job_wait);
                if late {
                    tracing::warn!(version_id = %row.version_id, "the classification did not answer in time");
                    classify::fail(&self.pool, row.id, CODE_TIMEOUT, now).await?;
                }
                return Ok(());
            }
            Err(ClientError::Permanent) => {
                return Ok(classify::fail(&self.pool, row.id, CODE_INTERNAL, now).await?);
            }
        };
        let output = result.output.as_ref().filter(|_| result.schema == SCHEMA);
        let Some(output) = output else {
            return Ok(classify::fail(&self.pool, row.id, CODE_NEEDS_CHECK, now).await?);
        };
        let (parts, groups) = classify::shape(&self.pool, row.version_id).await?;
        let positions: Vec<i32> = groups.iter().map(|(position, _)| *position).collect();
        let plan = plan_classification(output, &parts, &positions);
        let warned: Vec<String> = result
            .warnings
            .iter()
            .map(|warning| warning.path.clone())
            .collect();
        let needs_check = needs_check_paths(&warned, &plan.dropped);
        let ctx = Ctx {
            now,
            ids: self.ids.as_ref(),
        };
        let mut tx = self.pool.begin().await?;
        let wrote = classify::apply(&mut tx, ctx, row, &plan, &groups, &needs_check).await?;
        tx.commit().await?;
        if wrote {
            tracing::info!(version_id = %row.version_id, unsure = needs_check.len(), "a classification was applied");
        }
        Ok(())
    }
}
