//! Idempotency keys: a write sent again with the same key is answered from memory.
//! Scope is the caller (or the nil UUID for calls without one), the method, the path and the key.

use serde_json::Value;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// A first call that has not finished after this long is taken over by the next one.
pub const IN_PROGRESS_TAKEOVER_SECS: i64 = 60;

const INSERT: &str = "INSERT INTO idempotency_keys \
    (scope, method, path, key, request_hash, state, created_at) VALUES ($1, $2, $3, $4, $5, 'in_progress', $6) \
    ON CONFLICT DO NOTHING";
const SELECT: &str = "SELECT request_hash, state, status, body, created_at FROM idempotency_keys \
    WHERE scope = $1 AND method = $2 AND path = $3 AND key = $4";
const TAKE_OVER: &str = "UPDATE idempotency_keys SET created_at = $5, request_hash = $6 \
    WHERE scope = $1 AND method = $2 AND path = $3 AND key = $4 \
      AND state = 'in_progress' AND created_at <= $7";
const COMPLETE: &str = "UPDATE idempotency_keys SET state = 'done', status = $5, body = $6 \
    WHERE scope = $1 AND method = $2 AND path = $3 AND key = $4";
const ABANDON: &str = "DELETE FROM idempotency_keys \
    WHERE scope = $1 AND method = $2 AND path = $3 AND key = $4 AND state = 'in_progress'";

#[derive(Debug, Clone)]
pub struct Slot {
    pub scope: Uuid,
    pub method: String,
    pub path: String,
    pub key: Uuid,
}

#[derive(Debug, PartialEq)]
pub enum Begin {
    /// Nobody did this before: run it, then call [`complete`] or [`abandon`].
    Fresh,
    Replay {
        status: u16,
        body: Option<Value>,
    },
    Mismatch,
    InProgress,
}

#[derive(sqlx::FromRow)]
struct Stored {
    request_hash: Vec<u8>,
    state: String,
    status: Option<i32>,
    body: Option<Value>,
    created_at: OffsetDateTime,
}

pub async fn begin(
    pool: &PgPool,
    slot: &Slot,
    request_hash: &[u8],
    now: OffsetDateTime,
) -> Result<Begin, sqlx::Error> {
    let inserted = sqlx::query(INSERT)
        .bind(slot.scope)
        .bind(&slot.method)
        .bind(&slot.path)
        .bind(slot.key)
        .bind(request_hash)
        .bind(now)
        .execute(pool)
        .await?;
    if inserted.rows_affected() == 1 {
        return Ok(Begin::Fresh);
    }
    let stored: Option<Stored> = sqlx::query_as(SELECT)
        .bind(slot.scope)
        .bind(&slot.method)
        .bind(&slot.path)
        .bind(slot.key)
        .fetch_optional(pool)
        .await?;
    let Some(stored) = stored else {
        return Ok(Begin::InProgress);
    };
    if stored.request_hash != request_hash {
        return Ok(Begin::Mismatch);
    }
    if stored.state == "done" {
        let status = stored
            .status
            .and_then(|code| u16::try_from(code).ok())
            .unwrap_or(200);
        return Ok(Begin::Replay {
            status,
            body: stored.body,
        });
    }
    if now - stored.created_at < Duration::seconds(IN_PROGRESS_TAKEOVER_SECS) {
        return Ok(Begin::InProgress);
    }
    let taken = sqlx::query(TAKE_OVER)
        .bind(slot.scope)
        .bind(&slot.method)
        .bind(&slot.path)
        .bind(slot.key)
        .bind(now)
        .bind(request_hash)
        .bind(now - Duration::seconds(IN_PROGRESS_TAKEOVER_SECS))
        .execute(pool)
        .await?;
    Ok(if taken.rows_affected() == 1 {
        Begin::Fresh
    } else {
        Begin::InProgress
    })
}

pub async fn complete(
    pool: &PgPool,
    slot: &Slot,
    status: u16,
    body: Option<&Value>,
) -> Result<(), sqlx::Error> {
    sqlx::query(COMPLETE)
        .bind(slot.scope)
        .bind(&slot.method)
        .bind(&slot.path)
        .bind(slot.key)
        .bind(i32::from(status))
        .bind(body)
        .execute(pool)
        .await?;
    Ok(())
}

/// The call failed: forget the key so the caller can try again.
pub async fn abandon(pool: &PgPool, slot: &Slot) -> Result<(), sqlx::Error> {
    sqlx::query(ABANDON)
        .bind(slot.scope)
        .bind(&slot.method)
        .bind(&slot.path)
        .bind(slot.key)
        .execute(pool)
        .await?;
    Ok(())
}
