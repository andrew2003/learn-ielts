//! `content.contribution.reviewed.v1`: the learner is told what became of the test they gave.

use std::sync::Arc;

use async_nats::jetstream::Context;
use common::events::{
    Clock, ConsumerError, ConsumerSpec, EventContext, EventHandler, HandlerError, IdGenerator,
    ReceivedEvent, ensure_consumer, run_consumer,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::store::notifications::{self, New, Settings};

pub const CONTRIBUTION_SUBJECT: &str = "content.contribution.reviewed.v1";
pub const CONTRIBUTION_STREAM: &str = "CONTENT";
pub const CONTRIBUTION_CONSUMER: &str = "learning-contribution";

const DECISIONS: [&str; 3] = ["approve", "return", "reject"];

/// The fields read; others are dropped.
#[derive(Deserialize)]
struct Payload {
    contributor_id: Uuid,
    target_type: String,
    target_id: Uuid,
    decision: String,
}

pub struct ContributionHandler {
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
}

impl ContributionHandler {
    pub fn new(clock: Arc<dyn Clock>, ids: Arc<dyn IdGenerator>) -> Self {
        Self { clock, ids }
    }
}

impl EventHandler for ContributionHandler {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        if event.subject != CONTRIBUTION_SUBJECT {
            return Err(HandlerError::new("not a review event"));
        }
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("review event has the wrong shape"))?;
        if payload.target_type != "test" || !DECISIONS.contains(&payload.decision.as_str()) {
            return Err(HandlerError::new("review event has a value out of range"));
        }
        if event.user_id != Some(payload.contributor_id) {
            return Err(HandlerError::new("review event is for another user"));
        }
        let failed = |_| HandlerError::new("cannot keep the notification");
        let settings = notifications::settings(transaction, payload.contributor_id)
            .await
            .map_err(failed)?;
        if Settings::switched_off(settings.as_ref(), notifications::CONTENT) {
            return Ok(());
        }
        let now = self.clock.now();
        let new = New {
            id: self.ids.next_id(),
            user_id: payload.contributor_id,
            group: notifications::CONTENT,
            kind: "CONTENT_REVIEWED",
            params: json!({"decision": payload.decision}),
            screen: "test",
            target_id: Some(payload.target_id),
            dedupe_key: format!("reviewed:{}", event.event_id),
            deliver_at: now,
        };
        notifications::insert(transaction, &new, now)
            .await
            .map_err(failed)?;
        Ok(())
    }
}

/// Listens until the process stops. The stream of `content` must exist.
pub async fn run_contribution_consumer(
    jetstream: &Context,
    pool: &PgPool,
    handler: &ContributionHandler,
    context: &EventContext,
) -> Result<(), ConsumerError> {
    let spec = ConsumerSpec {
        stream: CONTRIBUTION_STREAM.to_owned(),
        durable_name: CONTRIBUTION_CONSUMER.to_owned(),
        filter_subject: CONTRIBUTION_SUBJECT.to_owned(),
    };
    let consumer = ensure_consumer(jetstream, &spec).await?;
    run_consumer(
        &consumer,
        pool,
        CONTRIBUTION_CONSUMER,
        handler,
        context,
        std::future::pending(),
    )
    .await;
    Ok(())
}
