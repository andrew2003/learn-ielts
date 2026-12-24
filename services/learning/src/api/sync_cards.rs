//! The card ops of `POST /api/v1/sync/changes` (F13-R01). Each follows the rules of the online
//! call it stands for, except that nothing is refused as stale: what cannot be applied as it is
//! comes back as a conflict for the learner to settle.

use std::slice;

use serde_json::{Map, Value, json};
use sqlx::{Connection, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::cards::{self as card_api, EditOp, Edited};
use super::errors::store_error;
use super::sync_changes::{OpError, Outcome, Rejection};
use crate::app::AppState;
use crate::cards::{self, SaveError, Saved};
use crate::store::cards::{self as store, CardRow};
use crate::store::sync;
use crate::vocab::headword_key;
use crate::wordbook;

const FIELD: &str = "field";
const DELETED_BUT_EDITED: &str = "deleted_but_edited";

fn id_of(map: &Map<String, Value>, key: &str) -> Result<Uuid, Rejection> {
    map.get(key)
        .and_then(Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok())
        .ok_or(Rejection::Invalid)
}

/// `card_create`: a new card takes the id the device chose. A meaning the learner already has a
/// card for is merged into it, and later ops may still name the id of the device.
pub(super) async fn create(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    map: &Map<String, Value>,
) -> Result<Outcome, OpError> {
    let card_id = id_of(map, "card_id")?;
    let body = map.get("card").and_then(Value::as_object);
    let (Some(body), 7) = (body, card_id.get_version_num()) else {
        return Err(Rejection::Invalid.into());
    };
    let request = card_api::request_of(state, body).map_err(|_| Rejection::Invalid)?;
    if sync::take_card_id(tx, user_id, card_id).await? {
        return Err(Rejection::Invalid.into());
    }
    let key = headword_key(&request.headword);
    let entries = wordbook::find(tx, slice::from_ref(&key))
        .await?
        .remove(&key)
        .unwrap_or_default();
    let saved = cards::save_as(state, tx, user_id, card_id, &request, &entries)
        .await
        .map_err(|error| match error {
            SaveError::DeckNotFound => Rejection::NotFound.into(),
            SaveError::UnknownSense | SaveError::TooManySentences => Rejection::Invalid.into(),
            SaveError::Store(error) => OpError::from(error),
        })?;
    let mut outcome = Outcome::default();
    if let Saved::Merged(existing) = saved {
        sync::keep_alias(tx, user_id, card_id, existing).await?;
        outcome.merged_into = Some((card_id, existing));
    }
    Ok(outcome)
}

/// The learner's card an op names, locked; the id may be the one of a merged card.
async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<CardRow, OpError> {
    let card_id = sync::alias(tx, user_id, card_id).await?.unwrap_or(card_id);
    let found = store::lock(tx, user_id, card_id).await?;
    Ok(found.ok_or(Rejection::NotFound)?)
}

async fn apply_edits(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card: &CardRow,
    edits: Vec<EditOp>,
    now: OffsetDateTime,
) -> Result<Edited, OpError> {
    card_api::edit_fields(tx, user_id, card, edits, now)
        .await
        // A field with no previous version to restore.
        .map_err(|error| match error.status() {
            422 => Rejection::Invalid.into(),
            _ => OpError::Failed(error),
        })
}

/// `card_edit`: field by field. An edit of a deleted card brings it back, and the learner is
/// asked.
pub(super) async fn edit(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    map: &Map<String, Value>,
) -> Result<Outcome, OpError> {
    let card_id = id_of(map, "card_id")?;
    let edits = map
        .get("edits")
        .and_then(Value::as_array)
        .ok_or(Rejection::Invalid)?;
    let edits = card_api::ops_of(edits).map_err(|_| Rejection::Invalid)?;
    let card = lock(tx, user_id, card_id).await?;
    let now = state.clock.now();
    let deleted = card.deleted_at.is_some();
    if deleted && !restore(tx, user_id, card.id).await? {
        // Another card holds this meaning now: the deleted one stays deleted.
        let fields = store::fields_of(tx, user_id, card.id).await?;
        let kept: Vec<Value> = edits
            .iter()
            .map(|op| {
                let current = fields.get(&op.field()).map_or(0, |row| row.revision);
                json!({"field": op.field().as_str(), "current_revision": current})
            })
            .collect();
        return Ok(Outcome {
            conflict: Some((card.id, DELETED_BUT_EDITED, kept)),
            ..Outcome::default()
        });
    }
    let edited = apply_edits(tx, user_id, &card, edits, now).await?;
    if deleted || edited.applied {
        store::bump(tx, user_id, card.id, now).await?;
    }
    let kind = if deleted {
        Some(DELETED_BUT_EDITED)
    } else {
        (!edited.conflicts.is_empty()).then_some(FIELD)
    };
    Ok(Outcome {
        conflict: kind.map(|kind| (card.id, kind, edited.conflicts)),
        ..Outcome::default()
    })
}

/// Brings a deleted card back, unless a live card has its meaning; then nothing changed.
async fn restore(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<bool, OpError> {
    let mut attempt = tx.begin().await?;
    let restored = store::set_deleted(&mut attempt, user_id, card_id, None)
        .await
        .map_err(store_error)?;
    if restored {
        attempt.commit().await?;
    } else {
        attempt.rollback().await?;
    }
    Ok(restored)
}

/// `card_delete`: only of the version the device saw. The id of a merged card deletes nothing,
/// because the card learnt before stays.
pub(super) async fn delete(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    map: &Map<String, Value>,
) -> Result<Outcome, OpError> {
    let card_id = id_of(map, "card_id")?;
    let base_revision = map
        .get("base_revision")
        .and_then(Value::as_i64)
        .and_then(|revision| i32::try_from(revision).ok())
        .filter(|revision| *revision >= 0)
        .ok_or(Rejection::Invalid)?;
    if sync::alias(tx, user_id, card_id).await?.is_some() {
        return Ok(Outcome::default());
    }
    let card = lock(tx, user_id, card_id).await?;
    if card.deleted_at.is_some() {
        return Ok(Outcome::default());
    }
    if card.revision != base_revision {
        return Ok(Outcome {
            conflict: Some((card.id, DELETED_BUT_EDITED, Vec::new())),
            ..Outcome::default()
        });
    }
    let now = state.clock.now();
    store::set_deleted(tx, user_id, card.id, Some(now)).await?;
    store::bump(tx, user_id, card.id, now).await?;
    Ok(Outcome::default())
}
