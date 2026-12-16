//! Asking ai-media for the jobs of one phase of a step, and telling whether they are finished.
//! A job is made in two moves that survive a crash: the row `new`, then the ask with a key made
//! from the step, then the job id is written. A crash in between repeats the ask and gets the
//! same job back.

use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::db::{self, AskedStep, JobRow, NewJobRow};
use super::{Driver, DriverError};
use crate::ai_media::{ClientError, NewJob};

/// A job a phase wants. `scope` tells the jobs of one phase apart.
#[derive(Debug, Clone)]
pub struct Spec {
    pub scope: String,
    pub kind: &'static str,
    pub input: Value,
}

/// Where a phase stands.
#[derive(Debug)]
pub enum Phase {
    Waiting,
    /// Every job ended, in the order of the specs.
    Finished(Vec<Ended>),
}

#[derive(Debug, Clone)]
pub struct Ended {
    pub scope: String,
    pub job_id: Option<Uuid>,
    pub failure: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: String,
    pub retryable: bool,
    /// The page the job says it could not read.
    pub page: Option<i32>,
}

/// The key of one ask: the same step run, phase and scope always give the same key.
pub fn idempotency_key(step: &AskedStep, phase: &str, scope: &str) -> Uuid {
    let mut hasher = Sha256::new();
    for part in [
        step.import_id.to_string().as_bytes(),
        step.step.as_str().as_bytes(),
        step.attempt.to_string().as_bytes(),
        phase.as_bytes(),
        scope.as_bytes(),
        step.input_hash.as_slice(),
    ] {
        hasher.update(part);
        hasher.update([0]);
    }
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

fn ended(row: &JobRow) -> Option<Ended> {
    let failure = match row.state.as_str() {
        "done" => None,
        "failed" => Some(Failure {
            code: row.code.clone().unwrap_or_else(|| "INTERNAL".to_owned()),
            retryable: row.retryable.unwrap_or(false),
            page: row.page,
        }),
        _ => return None,
    };
    Some(Ended {
        scope: row.scope.clone(),
        job_id: row.job_id,
        failure,
    })
}

impl Driver {
    /// Makes the jobs of the phase that do not exist yet and reports on all of them.
    pub async fn run_phase(
        &self,
        step: &AskedStep,
        phase: &str,
        specs: &[Spec],
    ) -> Result<Phase, DriverError> {
        let now = self.clock.now();
        for spec in specs {
            db::insert_job_row(
                &self.pool,
                &NewJobRow {
                    id: self.ids.next_id(),
                    import_id: step.import_id,
                    step: step.step,
                    attempt: step.attempt,
                    input_hash: &step.input_hash,
                    phase,
                    scope: &spec.scope,
                    kind: spec.kind,
                    now,
                },
            )
            .await?;
        }
        let rows = db::job_rows(&self.pool, step.import_id, step.step, step.attempt, phase).await?;
        for spec in specs {
            let Some(row) = rows.iter().find(|row| row.scope == spec.scope) else {
                continue;
            };
            if row.state == "new" {
                self.ask(step, phase, spec, row).await?;
            }
        }
        let rows = db::job_rows(&self.pool, step.import_id, step.step, step.attempt, phase).await?;
        let mut finished = Vec::with_capacity(specs.len());
        for spec in specs {
            match rows
                .iter()
                .find(|row| row.scope == spec.scope)
                .and_then(ended)
            {
                Some(end) => finished.push(end),
                None => return Ok(Phase::Waiting),
            }
        }
        Ok(Phase::Finished(finished))
    }

    pub(super) async fn ask(
        &self,
        step: &AskedStep,
        phase: &str,
        spec: &Spec,
        row: &JobRow,
    ) -> Result<(), DriverError> {
        let job = NewJob {
            kind: spec.kind.to_owned(),
            user_id: step.owner_id,
            resource_type: "import".to_owned(),
            resource_id: step.import_id,
            dedupe_key: format!(
                "{}:{}:{phase}:{}",
                step.import_id,
                step.step.as_str(),
                spec.scope
            ),
            idempotency_key: idempotency_key(step, phase, &spec.scope),
            input: spec.input.clone(),
        };
        match self.client.create_job(&job).await {
            Ok(job_id) => {
                db::mark_waiting(&self.pool, row.id, job_id, self.clock.now()).await?;
            }
            Err(ClientError::Retryable) => {
                tracing::warn!(import_id = %step.import_id, "ai-media cannot take the job now");
            }
            Err(ClientError::Permanent) => {
                tracing::warn!(import_id = %step.import_id, kind = spec.kind, "ai-media refused the job");
                db::fail_job_row(&self.pool, row.id, "INTERNAL", false, self.clock.now()).await?;
            }
        }
        Ok(())
    }
}
