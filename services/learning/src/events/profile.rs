//! `identity.profile.updated.v1`: the learner changed their profile, zone or settings, so the
//! copy kept here is asked for again the next time. The event holds no private value and none
//! is read from it.

use async_nats::jetstream::Context;
use common::events::{
    ConsumerError, ConsumerSpec, EventContext, EventHandler, HandlerError, ReceivedEvent,
    ensure_consumer, run_consumer,
};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::store::{notifications, profiles};

pub const PROFILE_SUBJECT: &str = "identity.profile.updated.v1";
pub const PROFILE_STREAM: &str = "IDENTITY";
pub const PROFILE_CONSUMER: &str = "learning-profile";

/// The only field read. Others (`version`, `changed_fields`) are dropped.
#[derive(Deserialize)]
struct Payload {
    user_id: Uuid,
}

pub struct ProfileHandler;

impl EventHandler for ProfileHandler {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        if event.subject != PROFILE_SUBJECT {
            return Err(HandlerError::new("not a profile event"));
        }
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("profile event has the wrong shape"))?;
        if event.user_id != Some(payload.user_id) {
            return Err(HandlerError::new("profile event is for another user"));
        }
        profiles::mark_stale(transaction, payload.user_id)
            .await
            .map_err(|_| HandlerError::new("cannot mark the profile"))?;
        // The zone or the reminder time may have moved: plan again.
        notifications::check_now(transaction, payload.user_id)
            .await
            .map_err(|_| HandlerError::new("cannot plan again"))?;
        Ok(())
    }
}

/// Listens until the process stops. The stream of `identity` must exist.
pub async fn run_profile_consumer(
    jetstream: &Context,
    pool: &PgPool,
    handler: &ProfileHandler,
    context: &EventContext,
) -> Result<(), ConsumerError> {
    let spec = ConsumerSpec {
        stream: PROFILE_STREAM.to_owned(),
        durable_name: PROFILE_CONSUMER.to_owned(),
        filter_subject: PROFILE_SUBJECT.to_owned(),
    };
    let consumer = ensure_consumer(jetstream, &spec).await?;
    run_consumer(
        &consumer,
        pool,
        PROFILE_CONSUMER,
        handler,
        context,
        std::future::pending(),
    )
    .await;
    Ok(())
}
