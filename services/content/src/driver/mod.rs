//! The import driver. It turns the steps an import asked for into jobs of ai-media, learns that
//! a job ended from its event, reads the result and records the step. The step state machine of
//! `domain::flow` is not changed: the driver answers the steps that machine asks for.
//!
//! One driver works on an import at a time (an advisory lock), and every move can be repeated:
//! jobs are asked for with a key made from the step, and a late or repeated answer is ignored by
//! `store::imports::record_step_result_by_worker`.

use std::sync::Arc;
use std::time::Duration;

use common::events::{Clock, IdGenerator, Outbox};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::ai_media::AiMedia;
use crate::domain::flow::Step;
use crate::store::Ctx;
use crate::store::imports::{FileProblem, ImportEnv, ImportError, Outcome, Recorded, StepReport};
use crate::store::objects::ObjectStore;

pub mod classify;
pub mod db;
pub mod done_copy;
pub mod draft;
pub mod events;
pub mod jobs;
pub mod merge;
pub mod steps;
pub mod suggest;

const MOVES_PER_IMPORT: usize = 10;
const IMPORTS_PER_PASS: i64 = 50;
const CODE_NEEDS_CHECK: &str = "NEEDS_CHECK";

#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("import error: {0}")]
    Import(#[from] ImportError),
}

/// What a step came to on this pass.
#[derive(Debug, Clone)]
pub enum StepEnd {
    /// Jobs are still running; look again later.
    Wait,
    Done {
        result: Value,
        output_hash: Vec<u8>,
        warnings: i32,
        /// Files the step could not read, written on their slots.
        problems: Vec<FileProblem>,
    },
    Fail {
        code: String,
        retryable: bool,
        problems: Vec<FileProblem>,
    },
}

impl StepEnd {
    pub fn fail(code: &str, retryable: bool) -> Self {
        Self::Fail {
            code: code.to_owned(),
            retryable,
            problems: Vec::new(),
        }
    }

    /// A step that failed because of files that the person can replace.
    pub fn fail_with(code: &str, retryable: bool, problems: Vec<FileProblem>) -> Self {
        Self::Fail {
            code: code.to_owned(),
            retryable,
            problems,
        }
    }
}

pub struct Driver {
    pub(crate) pool: PgPool,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) ids: Arc<dyn IdGenerator>,
    pub(crate) outbox: Outbox,
    pub(crate) client: Arc<dyn AiMedia>,
    pub(crate) job_wait: Duration,
    /// The file store, to read the words a speech engine wrote. Without it a part with no book
    /// transcript gets no speech-to-text transcript.
    pub(crate) objects: Option<Arc<dyn ObjectStore>>,
}

impl Driver {
    pub fn new(
        pool: PgPool,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdGenerator>,
        client: Arc<dyn AiMedia>,
        job_wait: Duration,
    ) -> Self {
        let outbox = Outbox::with_sources(common::db::Service::Content, clock.clone(), ids.clone());
        Self {
            pool,
            clock,
            ids,
            outbox,
            client,
            job_wait,
            objects: None,
        }
    }

    /// Lets the driver read the words files of the speech engine.
    #[must_use]
    pub fn with_objects(mut self, objects: Arc<dyn ObjectStore>) -> Self {
        self.objects = Some(objects);
        self
    }

    /// Starts the driver as one task. Keep the handle: dropping it does not stop the task.
    pub fn spawn(self: Arc<Self>, poll: Duration) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                if let Err(error) = self.drive_once().await {
                    tracing::warn!(error = %error, "the import driver could not finish a pass");
                }
                tokio::time::sleep(poll).await;
            }
        })
    }

    /// One pass over the imports that wait for an answer. Returns how many it looked at.
    pub async fn drive_once(&self) -> Result<usize, DriverError> {
        let cutoff = self.clock.now() - self.job_wait;
        let expired = db::time_out_jobs(&self.pool, cutoff).await?;
        if expired > 0 {
            tracing::warn!(jobs = expired, "jobs waited too long and were failed");
        }
        if let Err(error) = self.apply_suggestions().await {
            tracing::warn!(error = %error, "the suggestions could not be looked at");
        }
        if let Err(error) = self.apply_classifications().await {
            tracing::warn!(error = %error, "the classifications could not be looked at");
        }
        let asked = db::asked_steps(&self.pool, None, IMPORTS_PER_PASS).await?;
        let mut looked = 0;
        for first in asked {
            let mut conn = self.pool.acquire().await?;
            if !db::try_lock_import(&mut conn, first.import_id).await? {
                continue;
            }
            looked += 1;
            let result = self.drive_import(first.import_id).await;
            if !matches!(
                db::unlock_import(&mut conn, first.import_id).await,
                Ok(true)
            ) {
                // A lock that cannot be released must not return to the pool with the session.
                drop(conn.detach());
            }
            if let Err(error) = result {
                tracing::warn!(import_id = %first.import_id, error = %error, "an import could not be driven");
            }
        }
        Ok(looked)
    }

    async fn drive_import(&self, import_id: Uuid) -> Result<(), DriverError> {
        for _ in 0..MOVES_PER_IMPORT {
            let Some(step) = db::asked_steps(&self.pool, Some(import_id), 1)
                .await?
                .into_iter()
                .next()
            else {
                return Ok(());
            };
            let end = self.drive_step(&step).await?;
            if matches!(end, StepEnd::Wait) {
                return Ok(());
            }
            if self.finish(&step, end).await? == Recorded::Ignored {
                return Ok(());
            }
        }
        Ok(())
    }

    async fn drive_step(&self, step: &db::AskedStep) -> Result<StepEnd, DriverError> {
        match step.step {
            Step::Checked => self.checked(step).await,
            Step::Paged => self.paged(step).await,
            Step::TestsDetected => self.tests_detected(step).await,
            Step::Recognized => self.recognized(step).await,
            Step::Transcribed => self.transcribed(step).await,
            Step::Aligned => self.aligned(step).await,
            Step::TestsSelected | Step::Preview => Ok(StepEnd::Wait),
        }
    }

    /// Writes the end of a step. A result the store refuses becomes a `NEEDS_CHECK` failure.
    async fn finish(&self, step: &db::AskedStep, end: StepEnd) -> Result<Recorded, DriverError> {
        let (outcome, problems) = match end {
            StepEnd::Wait => return Ok(Recorded::Ignored),
            StepEnd::Done {
                result,
                output_hash,
                warnings,
                problems,
            } => (
                Outcome::Done {
                    result,
                    output_hash,
                    warnings,
                },
                problems,
            ),
            StepEnd::Fail {
                code,
                retryable,
                problems,
            } => (Outcome::Failed { code, retryable }, problems),
        };
        match self.record(step, outcome, &problems).await {
            Err(DriverError::Import(ImportError::Validation(_))) => {
                tracing::warn!(import_id = %step.import_id, "a step result was refused");
                self.record(
                    step,
                    Outcome::Failed {
                        code: CODE_NEEDS_CHECK.to_owned(),
                        retryable: true,
                    },
                    &[],
                )
                .await
            }
            other => other,
        }
    }

    async fn record(
        &self,
        step: &db::AskedStep,
        outcome: Outcome,
        problems: &[FileProblem],
    ) -> Result<Recorded, DriverError> {
        let mut tx = self.pool.begin().await?;
        let env = ImportEnv {
            ctx: Ctx {
                now: self.clock.now(),
                ids: self.ids.as_ref(),
            },
            outbox: &self.outbox,
        };
        let recorded = crate::store::imports::record_step_result_by_worker(
            &mut tx,
            env,
            StepReport {
                import_id: step.import_id,
                step: step.step,
                scope: crate::domain::flow::WHOLE_IMPORT,
                attempt: step.attempt,
                input_hash: &step.input_hash,
                outcome,
                problems,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(recorded)
    }
}
