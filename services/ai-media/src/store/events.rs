//! The events of a job. Payloads hold ids and codes only: never the input, the output or any
//! text.

use common::events::{EnqueueError, NewEvent, Outbox};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::domain::codes::JobCode;

pub const COMPLETED: &str = "ai-media.job.completed.v1";
pub const FAILED: &str = "ai-media.job.failed.v1";
pub const PROGRESSED: &str = "ai-media.job.progressed.v1";

/// The parts of a job row the events need.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EventJob {
    pub id: Uuid,
    pub kind: String,
    pub requested_by: String,
    pub user_id: Option<Uuid>,
    pub trace_id: String,
    pub resource_type: String,
    pub resource_id: Uuid,
    pub is_shadow: bool,
}

impl EventJob {
    /// Writes an event of this job. A second run that nobody asked for says nothing.
    pub async fn announce(
        &self,
        outbox: &Outbox,
        transaction: &mut Transaction<'_, Postgres>,
        event: NewEvent,
    ) -> Result<(), EnqueueError> {
        if !self.is_shadow {
            outbox.enqueue(transaction, event).await?;
        }
        Ok(())
    }

    fn resource(&self) -> Value {
        json!({"type": self.resource_type, "id": self.resource_id})
    }

    fn event(&self, name: &str, payload: Value) -> NewEvent {
        NewEvent {
            name: name.to_owned(),
            payload,
            user_id: self.user_id,
            trace_id: self.trace_id.clone(),
        }
    }

    pub fn completed(&self, result_version: i32) -> NewEvent {
        self.event(
            COMPLETED,
            json!({
                "job_id": self.id,
                "kind": self.kind,
                "requested_by": self.requested_by,
                "resource": self.resource(),
                "result_version": result_version,
            }),
        )
    }

    pub fn failed(&self, code: JobCode, retryable: bool) -> NewEvent {
        self.event(
            FAILED,
            json!({
                "job_id": self.id,
                "kind": self.kind,
                "code": code.as_str(),
                "retryable": retryable,
                "resource": self.resource(),
            }),
        )
    }

    pub fn progressed(&self, progress: i32) -> NewEvent {
        self.event(
            PROGRESSED,
            json!({"job_id": self.id, "kind": self.kind, "progress": progress}),
        )
    }
}

pub const EVENT_JOB_COLUMNS: &str = "id, kind, requested_by, user_id, trace_id, resource_type, \
    resource_id, shadow_of IS NOT NULL AS is_shadow";
