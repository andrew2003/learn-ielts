//! `Idempotency-Key` of the admin writes. The key, the change and the answer are saved in one
//! transaction: a second call with the key waits for the first and gets its answer, and a call
//! that changed nothing leaves no key behind.

use serde_json::Value;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, PartialEq)]
pub enum Claim {
    /// The key is new: do the work, then call [`record`] in the same transaction.
    Fresh,
    Replay {
        status: u16,
        body: Value,
    },
    /// The key was used for another request.
    Mismatch,
}

pub async fn claim(
    connection: &mut PgConnection,
    actor: Uuid,
    key: Uuid,
    request_hash: &[u8],
    now: OffsetDateTime,
) -> Result<Claim, sqlx::Error> {
    let inserted = sqlx::query(
        "INSERT INTO admin_idempotency (actor, key, request_hash, status, body, created_at) \
         VALUES ($1, $2, $3, 0, 'null', $4) ON CONFLICT DO NOTHING",
    )
    .bind(actor)
    .bind(key)
    .bind(request_hash)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    if inserted.rows_affected() == 1 {
        return Ok(Claim::Fresh);
    }
    let (stored_hash, status, body): (Vec<u8>, i32, Value) = sqlx::query_as(
        "SELECT request_hash, status, body FROM admin_idempotency WHERE actor = $1 AND key = $2",
    )
    .bind(actor)
    .bind(key)
    .fetch_one(&mut *connection)
    .await?;
    if stored_hash != request_hash {
        return Ok(Claim::Mismatch);
    }
    Ok(Claim::Replay {
        status: u16::try_from(status).unwrap_or(200),
        body,
    })
}

pub async fn record(
    connection: &mut PgConnection,
    actor: Uuid,
    key: Uuid,
    status: u16,
    body: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE admin_idempotency SET status = $3, body = $4 WHERE actor = $1 AND key = $2",
    )
    .bind(actor)
    .bind(key)
    .bind(i32::from(status))
    .bind(body)
    .execute(connection)
    .await?;
    Ok(())
}
