use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::two_factor::Failures;

/// A secret that was never used may be replaced; the count of wrong codes survives that.
const SAVE_PENDING: &str = "INSERT INTO staff_totp (user_id, secret_enc, nonce, created_at) \
    VALUES ($1, $2, $3, $4) \
    ON CONFLICT (user_id) DO UPDATE SET secret_enc = $2, nonce = $3, last_step = 0, created_at = $4 \
    WHERE staff_totp.enabled_at IS NULL";
const SELECT: &str = "SELECT secret_enc, nonce, enabled_at, last_step, failed_count, failed_since, \
    locked_until FROM staff_totp WHERE user_id = $1";
const SELECT_FOR_UPDATE: &str = "SELECT secret_enc, nonce, enabled_at, last_step, failed_count, \
    failed_since, locked_until FROM staff_totp WHERE user_id = $1 FOR UPDATE";
const SAVE_USE: &str = "UPDATE staff_totp SET last_step = $2, enabled_at = COALESCE(enabled_at, $3), \
    failed_count = 0, failed_since = NULL, locked_until = NULL WHERE user_id = $1";
const SAVE_FAILURES: &str = "UPDATE staff_totp SET failed_count = $2, failed_since = $3, \
    locked_until = $4 WHERE user_id = $1";
const DELETE_RECOVERY: &str = "DELETE FROM staff_recovery_codes WHERE user_id = $1";
const INSERT_RECOVERY: &str =
    "INSERT INTO staff_recovery_codes (user_id, code_hmac) SELECT $1, * FROM UNNEST($2::bytea[])";
const USE_RECOVERY: &str = "UPDATE staff_recovery_codes SET used_at = $3 \
    WHERE user_id = $1 AND code_hmac = $2 AND used_at IS NULL";
const DELETE_TOTP: &str = "DELETE FROM staff_totp WHERE user_id = $1";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TotpRow {
    pub secret_enc: Vec<u8>,
    pub nonce: Vec<u8>,
    pub enabled_at: Option<OffsetDateTime>,
    pub last_step: i64,
    failed_count: i32,
    failed_since: Option<OffsetDateTime>,
    locked_until: Option<OffsetDateTime>,
}

impl TotpRow {
    pub fn failures(&self) -> Failures {
        Failures {
            count: self.failed_count,
            since: self.failed_since,
            locked_until: self.locked_until,
        }
    }
}

/// `false` when two-step sign-in is already on; nothing is changed then.
pub async fn save_pending(
    connection: &mut PgConnection,
    user_id: Uuid,
    secret_enc: &[u8],
    nonce: &[u8],
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(SAVE_PENDING)
        .bind(user_id)
        .bind(secret_enc)
        .bind(nonce)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn get(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<TotpRow>, sqlx::Error> {
    sqlx::query_as(SELECT)
        .bind(user_id)
        .fetch_optional(connection)
        .await
}

/// Row lock: codes of one person are checked one after another, so none is used twice and every
/// wrong one is counted.
pub async fn lock(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<TotpRow>, sqlx::Error> {
    sqlx::query_as(SELECT_FOR_UPDATE)
        .bind(user_id)
        .fetch_optional(connection)
        .await
}

/// A right code: remembers its step, turns two-step sign-in on if it was off, forgets mistakes.
pub async fn save_use(
    connection: &mut PgConnection,
    user_id: Uuid,
    last_step: i64,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(SAVE_USE)
        .bind(user_id)
        .bind(last_step)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn save_failures(
    connection: &mut PgConnection,
    user_id: Uuid,
    failures: Failures,
) -> Result<(), sqlx::Error> {
    sqlx::query(SAVE_FAILURES)
        .bind(user_id)
        .bind(failures.count)
        .bind(failures.since)
        .bind(failures.locked_until)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn replace_recovery_codes(
    connection: &mut PgConnection,
    user_id: Uuid,
    hmacs: &[Vec<u8>],
) -> Result<(), sqlx::Error> {
    sqlx::query(DELETE_RECOVERY)
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT_RECOVERY)
        .bind(user_id)
        .bind(hmacs)
        .execute(connection)
        .await?;
    Ok(())
}

/// `true` for the one call that takes the code.
pub async fn use_recovery_code(
    connection: &mut PgConnection,
    user_id: Uuid,
    hmac: &[u8],
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(USE_RECOVERY)
        .bind(user_id)
        .bind(hmac)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// Turns two-step sign-in off. `false` when there was nothing to remove.
pub async fn remove(connection: &mut PgConnection, user_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query(DELETE_RECOVERY)
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    let done = sqlx::query(DELETE_TOTP)
        .bind(user_id)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}
