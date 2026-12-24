//! A worker: takes one job at a time, runs its handler, saves the outcome.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::events::{Clock, Outbox};
use sqlx::PgPool;
use tokio::sync::Notify;
use tokio::time::Instant;
use uuid::Uuid;

use super::handler::{JobContext, Registry};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::outage::{AfterFailure, Failure, after_failure};
use crate::store::StoreResult;
use crate::store::queue::{self, Claimed, Holder, Next};

#[derive(Debug, Clone)]
pub struct WorkerSettings {
    /// How long a job may run without a sign of life before another worker may take it.
    pub lease: Duration,
    /// Wait before attempt 2, then before attempt 3 (the last one is repeated if needed).
    pub retry_delays: Vec<Duration>,
    /// How often an idle worker looks for work when nobody woke it.
    pub poll: Duration,
}

impl WorkerSettings {
    fn delay_after(&self, attempt: i32, error: &JobError) -> Duration {
        if let Some(asked) = error.retry_after {
            return asked;
        }
        let index = usize::try_from(attempt.saturating_sub(1)).unwrap_or(0);
        self.retry_delays
            .get(index)
            .or(self.retry_delays.last())
            .copied()
            .unwrap_or(Duration::ZERO)
    }
}

pub struct Worker {
    id: String,
    pool: PgPool,
    clock: Arc<dyn Clock>,
    outbox: Arc<Outbox>,
    registry: Arc<Registry>,
    settings: Arc<WorkerSettings>,
    wake: Arc<Notify>,
}

impl Worker {
    pub fn new(
        pool: PgPool,
        clock: Arc<dyn Clock>,
        outbox: Arc<Outbox>,
        registry: Arc<Registry>,
        settings: Arc<WorkerSettings>,
        wake: Arc<Notify>,
    ) -> Self {
        Self {
            id: format!("worker-{}", Uuid::now_v7()),
            pool,
            clock,
            outbox,
            registry,
            settings,
            wake,
        }
    }

    /// Starts the worker in the background; it runs until the process stops.
    pub fn spawn(self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move { self.run_forever().await })
    }

    async fn run_forever(self) {
        loop {
            match self.run_once().await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => {
                    tracing::error!(error = %error, "the worker could not read the queue")
                }
            }
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(self.settings.poll) => {}
            }
        }
    }

    /// Sweeps dead jobs, then runs the next job if there is one. `true` when a job ran.
    pub async fn run_once(&self) -> StoreResult<bool> {
        let now = self.clock.now();
        queue::sweep_expired(&self.pool, &self.outbox, now).await?;
        let kinds = self.registry.kinds();
        if kinds.is_empty() {
            return Ok(false);
        }
        let Some(claimed) =
            queue::claim(&self.pool, &kinds, &self.id, now, now + self.settings.lease).await?
        else {
            return Ok(false);
        };
        self.run_claimed(claimed).await?;
        Ok(true)
    }

    async fn run_claimed(&self, claimed: Claimed) -> StoreResult<()> {
        let holder = Holder {
            job_id: claimed.id,
            worker: self.id.clone(),
            attempt: claimed.attempt,
        };
        let attempt = claimed.attempt;
        let max_attempts = claimed.max_attempts;
        let kind = claimed.kind.clone();
        let has_fallback = claimed.has_fallback;
        let uses_fallback = claimed.uses_fallback;
        let waits = claimed.waits;
        let created_at = claimed.created_at;
        let trace_id = claimed.trace_id.clone();
        let Some(handler) = self.registry.get(&claimed.kind) else {
            return Ok(());
        };
        let deadline = Arc::new(Mutex::new(Instant::now() + self.settings.lease));
        let context = JobContext::new(
            claimed,
            holder.clone(),
            self.pool.clone(),
            self.outbox.clone(),
            self.clock.clone(),
            self.settings.lease,
            deadline.clone(),
        );
        let outcome = common::trace::scope(trace_id, async {
            let mut task = tokio::spawn(async move { handler.run(&context).await });
            loop {
                let due = *deadline
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                tokio::select! {
                    joined = &mut task => {
                        break match joined {
                            Ok(result) => result,
                            Err(_panicked_or_aborted) => {
                                Err(JobError::retryable(JobCode::Internal))
                            }
                        };
                    }
                    () = tokio::time::sleep_until(due) => {
                        let latest = *deadline
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if latest <= due {
                            task.abort();
                            break Err(JobError::retryable(JobCode::Internal));
                        }
                    }
                }
            }
        })
        .await;
        let now = self.clock.now();
        let saved = match outcome {
            Ok(output) => {
                queue::finish_success(&self.pool, &self.outbox, &holder, &output, now).await
            }
            Err(error) => {
                let after = after_failure(&Failure {
                    kind: &kind,
                    error,
                    attempt,
                    max_attempts,
                    has_fallback,
                    uses_fallback,
                    waits,
                    age: Duration::try_from(now - created_at).unwrap_or_default(),
                    retry_delay: self.settings.delay_after(attempt, &error),
                });
                let next = match after {
                    AfterFailure::Retry(delay) => Next::Retry {
                        run_after: now + delay,
                    },
                    AfterFailure::SwitchToFallback => Next::SwitchToFallback { run_after: now },
                    AfterFailure::Wait(delay) => Next::Wait {
                        run_after: now + delay,
                    },
                    AfterFailure::Fail => Next::Fail,
                };
                queue::finish_error(&self.pool, &self.outbox, &holder, &error, next, now).await
            }
        };
        match saved {
            Ok(true) => {}
            Ok(false) => {
                tracing::info!(job_id = %holder.job_id, "the job was no longer held; its outcome was dropped")
            }
            Err(error) => {
                tracing::error!(error = %error, job_id = %holder.job_id, "cannot save the outcome of a job");
            }
        }
        Ok(())
    }
}
