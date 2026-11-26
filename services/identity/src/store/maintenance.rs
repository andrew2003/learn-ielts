use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use crate::domain::session::ROTATED_TOKEN_KEEP_DAYS;

const KEEP_IDEMPOTENCY_HOURS: i64 = 24;
const KEEP_OTP_HOURS: i64 = 24;
const KEEP_SESSION_DAYS: i64 = 30;

const DELETE_IDEMPOTENCY: &str = "DELETE FROM idempotency_keys WHERE created_at < $1";
const DELETE_OTP: &str = "DELETE FROM otp_codes WHERE created_at < $1";
const DELETE_ROTATED_TOKENS: &str =
    "DELETE FROM refresh_tokens WHERE rotated_at IS NOT NULL AND rotated_at < $1";
/// Removing the device removes its session (and the session's refresh values) with it.
const DELETE_DEAD_SESSIONS: &str = "DELETE FROM devices WHERE id IN \
    (SELECT device_id FROM sessions WHERE revoked_at < $1 OR expires_at < $1)";

#[derive(Debug, PartialEq, Eq)]
pub struct Deleted {
    pub idempotency_keys: u64,
    pub otp_codes: u64,
    pub refresh_tokens: u64,
    pub devices: u64,
}

/// Deletes rows past their keeping time. A row exactly at the edge stays.
pub async fn run(pool: &PgPool, now: OffsetDateTime) -> Result<Deleted, sqlx::Error> {
    let idempotency_keys = sqlx::query(DELETE_IDEMPOTENCY)
        .bind(now - Duration::hours(KEEP_IDEMPOTENCY_HOURS))
        .execute(pool)
        .await?
        .rows_affected();
    let otp_codes = sqlx::query(DELETE_OTP)
        .bind(now - Duration::hours(KEEP_OTP_HOURS))
        .execute(pool)
        .await?
        .rows_affected();
    let refresh_tokens = sqlx::query(DELETE_ROTATED_TOKENS)
        .bind(now - Duration::days(ROTATED_TOKEN_KEEP_DAYS))
        .execute(pool)
        .await?
        .rows_affected();
    let devices = sqlx::query(DELETE_DEAD_SESSIONS)
        .bind(now - Duration::days(KEEP_SESSION_DAYS))
        .execute(pool)
        .await?
        .rows_affected();
    Ok(Deleted {
        idempotency_keys,
        otp_codes,
        refresh_tokens,
        devices,
    })
}
