//! The steps every call on an attempt shares: lock the row, let the clock settle it, check the
//! lease and note that the holder is alive. A refusal that follows a change by the clock still
//! commits that change.

use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::error::{ApiError, ApiResult, problems};
use crate::app::AppState;
use crate::domain::lease;
use crate::store::attempts::{self, AttemptRow};
use crate::store::clock;
use crate::store::error::StoreError;

pub type Tx = Transaction<'static, Postgres>;

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        tracing::error!(error = ?error, "store error");
        Self::from(common::problem::Problem::internal())
    }
}

/// The attempt of `user_id`, locked and settled. Another person's attempt is a `404`.
pub async fn locked(
    state: &AppState,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> ApiResult<(Tx, AttemptRow, Vec<u8>)> {
    let mut tx = state.pool.begin().await?;
    let (row, hash) = attempts::lock_owned(&mut tx, user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let row = clock::settle(&mut tx, &state.outbox, row, now).await?;
    Ok((tx, row, hash))
}

/// Commits what the clock did, then refuses.
pub async fn refuse<T>(tx: Tx, error: ApiError) -> ApiResult<T> {
    tx.commit().await?;
    Err(error)
}

/// A call that needs the lease: not submitted, the right token, then the holder is alive (a
/// pause ends, a leave is cleared).
pub async fn with_lease(
    state: &AppState,
    user_id: Uuid,
    id: Uuid,
    token: &str,
    now: OffsetDateTime,
) -> ApiResult<(Tx, AttemptRow)> {
    let (mut tx, row, hash) = locked(state, user_id, id, now).await?;
    if row.state().is_submitted() {
        return refuse(tx, problems::already_submitted()).await;
    }
    if !lease::matches(token, &hash) {
        return refuse(tx, problems::lease_lost()).await;
    }
    let row = clock::alive(&mut tx, row, now).await?;
    Ok((tx, row))
}
