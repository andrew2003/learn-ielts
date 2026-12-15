//! Events of this service, written in the transaction of the change they tell about. They carry
//! ids, codes and counts only: no answer, key, essay or token.

use common::events::{NewEvent, Outbox};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::attempts::AttemptRow;
use super::error::StoreError;

pub const SUBMITTED: &str = "practice.attempt.submitted.v1";
pub const GRADED: &str = "practice.attempt.graded.v1";
pub const REGRADED: &str = "practice.attempt.regraded.v1";

async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    outbox: &Outbox,
    name: &str,
    user_id: Uuid,
    payload: Value,
) -> Result<Uuid, StoreError> {
    let id = outbox
        .enqueue(
            tx,
            NewEvent {
                name: name.to_owned(),
                payload,
                user_id: Some(user_id),
                trace_id: common::trace::current(),
            },
        )
        .await?;
    Ok(id)
}

/// The attempt was closed, by the learner or by time.
pub async fn submitted(
    tx: &mut Transaction<'_, Postgres>,
    outbox: &Outbox,
    row: &AttemptRow,
) -> Result<(), StoreError> {
    let payload = json!({
        "attempt_id": row.id,
        "kind": "objective",
        "skill": row.skill,
        "mode": row.mode,
    });
    enqueue(tx, outbox, SUBMITTED, row.user_id, payload).await?;
    Ok(())
}

/// What a grade tells the rest of the system.
pub struct Graded<'a> {
    pub row: &'a AttemptRow,
    pub grade_version: i32,
    pub raw: i32,
    pub band: Option<f64>,
    pub flags: &'a [String],
    pub wrong_question_ids: &'a [Uuid],
}

fn graded_payload(graded: &Graded<'_>) -> Value {
    let mut payload = json!({
        "attempt_id": graded.row.id,
        "user_id": graded.row.user_id,
        "section_ids": [graded.row.section_id],
        "grade_version": graded.grade_version,
        "skill": graded.row.skill,
        "mode": graded.row.mode,
        "raw": graded.raw,
        "flags": graded.flags,
        "wrong_question_ids": graded.wrong_question_ids,
    });
    if let (Some(band), Some(map)) = (graded.band, payload.as_object_mut()) {
        map.insert("band".to_owned(), json!(band));
    }
    payload
}

/// Returns the id of the event, which the grade row keeps.
pub async fn graded(
    tx: &mut Transaction<'_, Postgres>,
    outbox: &Outbox,
    graded: &Graded<'_>,
) -> Result<Uuid, StoreError> {
    enqueue(
        tx,
        outbox,
        GRADED,
        graded.row.user_id,
        graded_payload(graded),
    )
    .await
}

/// A grade added after the learner corrected an answer key: the graded payload plus the id of the
/// correction. Returns the id of the event, which the grade row keeps.
pub async fn regraded(
    tx: &mut Transaction<'_, Postgres>,
    outbox: &Outbox,
    graded: &Graded<'_>,
    correction_id: Uuid,
) -> Result<Uuid, StoreError> {
    let mut payload = graded_payload(graded);
    if let Some(map) = payload.as_object_mut() {
        map.insert("correction_id".to_owned(), json!(correction_id));
    }
    enqueue(tx, outbox, REGRADED, graded.row.user_id, payload).await
}
