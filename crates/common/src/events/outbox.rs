use std::sync::Arc;

use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::clock::{Clock, IdGenerator, SystemClock, UuidV7Generator};
use super::name::{EventName, EventNameError};
use crate::db::Service;

/// Events carry codes and ids, never essays, recordings, transcripts or answers.
pub const MAX_EVENT_PAYLOAD_BYTES: usize = 16 * 1024;

const INSERT_EVENT: &str = "INSERT INTO outbox_events \
    (event_id, subject, payload, user_id, trace_id, schema_version, occurred_at, created_at, next_attempt_at) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $7)";

#[derive(Debug, Clone)]
pub struct NewEvent {
    /// `<service>.<object>.<past verb>.v<N>`, also the NATS subject.
    pub name: String,
    pub payload: Value,
    pub user_id: Option<Uuid>,
    pub trace_id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum EnqueueError {
    #[error(transparent)]
    Name(#[from] EventNameError),
    #[error("event payload is {size} bytes; the limit is {max} bytes")]
    PayloadTooLarge { size: usize, max: usize },
    #[error("event payload cannot be written as JSON: {0}")]
    Payload(#[from] serde_json::Error),
    #[error("database error while writing the event: {0}")]
    Database(#[from] sqlx::Error),
}

/// Writes events of one service into its `outbox_events` table.
pub struct Outbox {
    service: Service,
    subject_root: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
}

impl Outbox {
    pub fn new(service: Service) -> Self {
        Self::with_sources(service, Arc::new(SystemClock), Arc::new(UuidV7Generator))
    }

    pub fn with_sources(
        service: Service,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdGenerator>,
    ) -> Self {
        Self {
            service,
            subject_root: service.migrations_dir_name().to_owned(),
            clock,
            ids,
        }
    }

    /// For tests that need their own stream: subjects start with `<service>-<suffix>` instead
    /// of `<service>`. Any other root is refused later, when an event is written.
    #[must_use]
    pub fn with_subject_root(mut self, root: &str) -> Self {
        root.clone_into(&mut self.subject_root);
        self
    }

    /// Inserts the event inside the caller's transaction. Nothing is sent to NATS here; if the
    /// transaction rolls back, the event is gone with the data.
    pub async fn enqueue(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: NewEvent,
    ) -> Result<Uuid, EnqueueError> {
        let name = EventName::parse(&event.name)?;
        name.check_service(self.service, &self.subject_root)?;
        let size = serde_json::to_vec(&event.payload)?.len();
        if size > MAX_EVENT_PAYLOAD_BYTES {
            return Err(EnqueueError::PayloadTooLarge {
                size,
                max: MAX_EVENT_PAYLOAD_BYTES,
            });
        }
        let event_id = self.ids.next_id();
        let now = self.clock.now();
        sqlx::query(INSERT_EVENT)
            .bind(event_id)
            .bind(name.as_str())
            .bind(&event.payload)
            .bind(event.user_id)
            .bind(&event.trace_id)
            .bind(i32::try_from(name.schema_version()).unwrap_or(i32::MAX))
            .bind(now)
            .execute(&mut **transaction)
            .await?;
        Ok(event_id)
    }
}
