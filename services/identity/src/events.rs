//! The events this service writes, always inside the transaction that changes the data.
//! Payloads carry ids and field names, never values a person typed.

use common::events::{EnqueueError, NewEvent, Outbox};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::store::sessions;

pub async fn user_created(
    outbox: &Outbox,
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    locale: &str,
    tz: &str,
    trace_id: &str,
) -> Result<(), EnqueueError> {
    outbox
        .enqueue(
            transaction,
            NewEvent {
                name: "identity.user.created.v1".to_owned(),
                payload: json!({"user_id": user_id, "locale": locale, "tz": tz}),
                user_id: Some(user_id),
                trace_id: trace_id.to_owned(),
            },
        )
        .await
        .map(|_| ())
}

pub async fn session_revoked(
    outbox: &Outbox,
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    device_id: Uuid,
    trace_id: &str,
) -> Result<(), EnqueueError> {
    outbox
        .enqueue(
            transaction,
            NewEvent {
                name: "identity.session.revoked.v1".to_owned(),
                payload: json!({"user_id": user_id, "session_id": session_id, "device_id": device_id}),
                user_id: Some(user_id),
                trace_id: trace_id.to_owned(),
            },
        )
        .await
        .map(|_| ())
}

/// Ends every session of the user, as an administrator or a server command does, and announces
/// each one. Returns how many ended.
pub async fn sign_out_everywhere(
    outbox: &Outbox,
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    now: OffsetDateTime,
    trace_id: &str,
) -> Result<usize, EnqueueError> {
    let ended = sessions::revoke_all(transaction, user_id, now).await?;
    for (session_id, device_id) in &ended {
        session_revoked(
            outbox,
            transaction,
            user_id,
            *session_id,
            *device_id,
            trace_id,
        )
        .await?;
    }
    Ok(ended.len())
}

pub async fn profile_updated(
    outbox: &Outbox,
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    version: i32,
    changed_fields: &[&str],
    trace_id: &str,
) -> Result<(), EnqueueError> {
    outbox
        .enqueue(
            transaction,
            NewEvent {
                name: "identity.profile.updated.v1".to_owned(),
                payload: json!({"user_id": user_id, "version": version, "changed_fields": changed_fields}),
                user_id: Some(user_id),
                trace_id: trace_id.to_owned(),
            },
        )
        .await
        .map(|_| ())
}
