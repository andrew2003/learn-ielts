//! `practice.attempt.graded.v1` as "this learner has finished this section". The payload is read
//! into a closed shape: a field that is not named here, at any depth, is dropped and never
//! stored. Error texts never carry the payload.

use common::events::{EventHandler, HandlerError, ReceivedEvent};
use common::taxonomy::Skill;
use serde::Deserialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::store::section_done::{self, Done};

pub const CONSUMER: &str = "content-done-copy";
pub const GRADED: &str = "practice.attempt.graded.v1";
/// A part of a section is not the section.
pub const GROUP_SELECTION: &str = "GROUP_SELECTION";

const MAX_SECTIONS: usize = 64;
const MAX_FLAGS: usize = 32;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Exam,
    Practice,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Exam => "exam",
            Self::Practice => "practice",
        }
    }
}

#[derive(Debug, Deserialize)]
struct Payload {
    attempt_id: Uuid,
    user_id: Uuid,
    section_ids: Vec<Uuid>,
    skill: Skill,
    mode: Mode,
    #[serde(default)]
    flags: Vec<String>,
}

pub struct DoneCopy;

impl EventHandler for DoneCopy {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        if event.subject != GRADED {
            return Ok(());
        }
        let payload: Payload = serde_json::from_value(event.payload.clone())
            .map_err(|_| HandlerError::new("grading event has the wrong shape"))?;
        if payload.section_ids.len() > MAX_SECTIONS || payload.flags.len() > MAX_FLAGS {
            return Err(HandlerError::new("grading event has a value out of range"));
        }
        if event.user_id != Some(payload.user_id) {
            return Err(HandlerError::new("grading event is for another user"));
        }
        if payload.flags.iter().any(|flag| flag == GROUP_SELECTION) {
            return Ok(());
        }
        section_done::insert_done(
            transaction,
            &Done {
                user_id: payload.user_id,
                attempt_id: payload.attempt_id,
                section_ids: &payload.section_ids,
                skill: payload.skill.as_str(),
                mode: payload.mode.as_str(),
                graded_at: event.occurred_at,
            },
        )
        .await?;
        Ok(())
    }
}
