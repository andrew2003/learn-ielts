//! `ai-media.profile.activated.v1`: another model or prompt grades from now on. The moment is
//! kept to be marked on the charts (F12-R01). The event names a task, never a learner.

use async_nats::jetstream::Context;
use common::events::{
    ConsumerError, ConsumerSpec, EventContext, EventHandler, HandlerError, ReceivedEvent,
    ensure_consumer, run_consumer,
};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};

use crate::store::attempt_progress;

pub const ACTIVATED_SUBJECT: &str = "ai-media.profile.activated.v1";
pub const MODEL_STREAM: &str = "AI_MEDIA";
pub const MODEL_CONSUMER: &str = "learning-models";

#[derive(Deserialize)]
struct Payload {
    task: String,
    profile_version: i32,
}

pub struct ModelHandler;

impl EventHandler for ModelHandler {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        if event.subject != ACTIVATED_SUBJECT {
            return Err(HandlerError::new("not a model event"));
        }
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("model event has the wrong shape"))?;
        attempt_progress::add_model_change(
            transaction,
            event.event_id,
            &payload.task,
            payload.profile_version,
            event.occurred_at,
        )
        .await
        .map_err(|_| HandlerError::new("cannot keep the model change"))?;
        Ok(())
    }
}

/// Listens until the process stops. The stream of `ai-media` must exist.
pub async fn run_model_consumer(
    jetstream: &Context,
    pool: &PgPool,
    handler: &ModelHandler,
    context: &EventContext,
) -> Result<(), ConsumerError> {
    let spec = ConsumerSpec {
        stream: MODEL_STREAM.to_owned(),
        durable_name: MODEL_CONSUMER.to_owned(),
        filter_subject: ACTIVATED_SUBJECT.to_owned(),
    };
    let consumer = ensure_consumer(jetstream, &spec).await?;
    run_consumer(
        &consumer,
        pool,
        MODEL_CONSUMER,
        handler,
        context,
        std::future::pending(),
    )
    .await;
    Ok(())
}
