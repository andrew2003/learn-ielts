//! `learning.error.recorded.v1` of this service: the error is put in line to become a word card.

use std::sync::Arc;

use async_nats::jetstream::Context;
use common::events::{
    Clock, ConsumerError, ConsumerSpec, EventContext, EventHandler, HandlerError, ReceivedEvent,
    ensure_consumer, run_consumer,
};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::store::error_words;

pub const ERROR_WORDS_CONSUMER: &str = "learning-error-words";
const STREAM: &str = "LEARNING";

/// The only field read; the codes of the event are looked up again when the card is made.
#[derive(Deserialize)]
struct Payload {
    error_id: Uuid,
}

pub struct ErrorRecordedHandler {
    clock: Arc<dyn Clock>,
}

impl ErrorRecordedHandler {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl EventHandler for ErrorRecordedHandler {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        if event.subject != crate::apply::EVENT_NAME {
            return Err(HandlerError::new("not an error event"));
        }
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("error event has the wrong shape"))?;
        let user_id = event
            .user_id
            .ok_or_else(|| HandlerError::new("error event names no user"))?;
        error_words::add(transaction, user_id, payload.error_id, self.clock.now())
            .await
            .map_err(|_| HandlerError::new("cannot keep the error"))?;
        Ok(())
    }
}

/// Listens until the process stops. The stream of this service must exist.
pub async fn run_error_word_consumer(
    jetstream: &Context,
    pool: &PgPool,
    handler: &ErrorRecordedHandler,
    context: &EventContext,
) -> Result<(), ConsumerError> {
    let spec = ConsumerSpec {
        stream: STREAM.to_owned(),
        durable_name: ERROR_WORDS_CONSUMER.to_owned(),
        filter_subject: crate::apply::EVENT_NAME.to_owned(),
    };
    let consumer = ensure_consumer(jetstream, &spec).await?;
    run_consumer(
        &consumer,
        pool,
        ERROR_WORDS_CONSUMER,
        handler,
        context,
        std::future::pending(),
    )
    .await;
    Ok(())
}
