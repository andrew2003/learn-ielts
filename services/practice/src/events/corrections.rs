//! `content.answer.corrected.v1`: the learner corrected the answer key of one question for
//! themselves. The handler writes one row of `regrade_requests` in its own transaction and makes
//! no call to anybody; the worker in `regrade` does the grading. The payload is read into a
//! closed shape: a field that is not named here is dropped. Error texts never carry the payload.

use std::sync::Arc;

use common::events::{Clock, EventHandler, HandlerError, ReceivedEvent};
use serde::Deserialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::store::regrades::{self, NewRequest, STATE_IGNORED, STATE_PENDING};

pub const CONSUMER: &str = "practice-corrections";
pub const CORRECTED: &str = "content.answer.corrected.v1";
/// The only scope this service regrades for: the learner's own key.
pub const SCOPE_USER: &str = "user";
pub const CODE_SCOPE_NOT_SUPPORTED: &str = "SCOPE_NOT_SUPPORTED";

#[derive(Debug, Deserialize)]
struct Payload {
    correction_id: Uuid,
    question_id: Uuid,
    version_id: Uuid,
    scope: String,
    user_id: Uuid,
}

pub struct Corrections {
    clock: Arc<dyn Clock>,
}

impl Corrections {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl EventHandler for Corrections {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        if event.subject != CORRECTED {
            return Ok(());
        }
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("correction event has the wrong shape"))?;
        if event.user_id != Some(payload.user_id) {
            return Err(HandlerError::new("correction event is for another user"));
        }
        let own = payload.scope == SCOPE_USER;
        let inserted = regrades::insert_request(
            transaction,
            &NewRequest {
                correction_id: payload.correction_id,
                user_id: payload.user_id,
                version_id: payload.version_id,
                question_id: payload.question_id,
                state: if own { STATE_PENDING } else { STATE_IGNORED },
                code: (!own).then_some(CODE_SCOPE_NOT_SUPPORTED),
                now: self.clock.now(),
            },
        )
        .await?;
        if inserted && !own {
            tracing::info!("a correction for all learners was left to the admin path");
        }
        Ok(())
    }
}
