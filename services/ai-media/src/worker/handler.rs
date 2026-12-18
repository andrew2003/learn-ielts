//! What a handler sees of its job, and the list of handlers by kind.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::events::{Clock, Outbox};
use futures_util::future::BoxFuture;
use serde_json::Value;
use sqlx::PgPool;
use tokio::time::Instant;
use uuid::Uuid;

use crate::domain::codes::JobError;
use crate::domain::output::JobOutput;
use crate::domain::profile::ProfileSnapshot;
use crate::store::queue::{self, Holder};

/// One kind of job. A handler returns an output, or an error with a code of the fixed list.
pub trait JobHandler: Send + Sync {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>>;
}

/// The handlers of this process, by kind. A kind without a handler waits in the queue.
#[derive(Default, Clone)]
pub struct Registry {
    handlers: BTreeMap<String, Arc<dyn JobHandler>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with(mut self, kind: &str, handler: Arc<dyn JobHandler>) -> Self {
        self.handlers.insert(kind.to_owned(), handler);
        self
    }

    pub fn kinds(&self) -> Vec<String> {
        self.handlers.keys().cloned().collect()
    }

    pub fn get(&self, kind: &str) -> Option<Arc<dyn JobHandler>> {
        self.handlers.get(kind).cloned()
    }
}

/// The job being run, and the ways to report on it. Cheap to clone.
#[derive(Clone)]
pub struct JobContext {
    pub id: Uuid,
    pub kind: String,
    pub input: Value,
    pub profile: Option<ProfileSnapshot>,
    /// The user the job works for, when it has one.
    pub user_id: Option<Uuid>,
    /// 1 for the first run.
    pub attempt: u32,
    pub trace_id: String,
    holder: Holder,
    pool: PgPool,
    outbox: Arc<Outbox>,
    clock: Arc<dyn Clock>,
    lease: Duration,
    deadline: Arc<Mutex<Instant>>,
}

impl JobContext {
    pub(crate) fn new(
        claimed: crate::store::queue::Claimed,
        holder: Holder,
        pool: PgPool,
        outbox: Arc<Outbox>,
        clock: Arc<dyn Clock>,
        lease: Duration,
        deadline: Arc<Mutex<Instant>>,
    ) -> Self {
        Self {
            id: claimed.id,
            kind: claimed.kind,
            input: claimed.input,
            profile: claimed.profile,
            user_id: claimed.user_id,
            attempt: u32::try_from(claimed.attempt).unwrap_or(1),
            trace_id: claimed.trace_id,
            holder,
            pool,
            outbox,
            clock,
            lease,
            deadline,
        }
    }

    /// The service's own database, for handlers that keep their own rows.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// The time of the service clock.
    pub fn now(&self) -> time::OffsetDateTime {
        self.clock.now()
    }

    /// What the job is doing now, as a short code the app can show.
    pub async fn set_step(&self, step: &str) {
        if let Err(error) = queue::set_step(&self.pool, &self.holder, step).await {
            tracing::warn!(error = %error, job_id = %self.id, "cannot save the step");
        }
    }

    /// Raises the progress (0 to 100; it never goes down) and extends the lease.
    pub async fn report_progress(&self, progress: u8) {
        let lease_until = self.clock.now() + self.lease;
        *self
            .deadline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Instant::now() + self.lease;
        let value = i32::from(progress.min(100));
        if let Err(error) =
            queue::report_progress(&self.pool, &self.outbox, &self.holder, value, lease_until).await
        {
            tracing::warn!(error = %error, job_id = %self.id, "cannot save the progress");
        }
    }

    /// `true` once the job was cancelled, or taken over after the lease passed: stop working.
    pub async fn is_cancelled(&self) -> bool {
        match queue::is_held(&self.pool, &self.holder).await {
            Ok(held) => !held,
            Err(error) => {
                tracing::warn!(error = %error, job_id = %self.id, "cannot read the job state");
                false
            }
        }
    }
}
