use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::domain::profile::DeviceInfo;
use crate::domain::session::ROTATED_TOKEN_KEEP_DAYS;

const INSERT_DEVICE: &str = "INSERT INTO devices \
    (id, user_id, name, platform, app_version, created_at, last_used_at) \
    VALUES ($1, $2, $3, $4, $5, $6, $6)";
const INSERT_SESSION: &str = "INSERT INTO sessions \
    (id, user_id, device_id, created_at, last_refreshed_at, expires_at, current_token_hash) \
    VALUES ($1, $2, $3, $4, $4, $5, $6)";
const INSERT_TOKEN: &str =
    "INSERT INTO refresh_tokens (token_hash, session_id, issued_at) VALUES ($1, $2, $3)";
const SESSION_OF_TOKEN: &str = "SELECT session_id FROM refresh_tokens WHERE token_hash = $1";
const LOCK_SESSION: &str = "SELECT id, user_id, device_id, created_at, expires_at, revoked_at, \
    current_token_hash, previous_token_hash, rotated_at, two_factor_at \
    FROM sessions WHERE id = $1 FOR UPDATE";
const MARK_TWO_FACTOR: &str = "UPDATE sessions SET two_factor_at = $3 \
    WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL";
const PASSED_TWO_FACTOR: &str = "SELECT two_factor_at IS NOT NULL FROM sessions \
    WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL";
const REVOKE_ALL: &str = "UPDATE sessions SET revoked_at = $2, revoked_reason = 'admin' \
    WHERE user_id = $1 AND revoked_at IS NULL RETURNING id, device_id";
const MARK_TOKEN_ROTATED: &str = "UPDATE refresh_tokens SET rotated_at = $2 WHERE token_hash = $1";
const DELETE_OLD_TOKENS: &str = "DELETE FROM refresh_tokens WHERE session_id = $1 AND rotated_at IS NOT NULL AND rotated_at < $2";
const ROTATE_SESSION: &str = "UPDATE sessions SET previous_token_hash = current_token_hash, \
    current_token_hash = $2, rotated_at = $3, last_refreshed_at = $3, expires_at = $4 WHERE id = $1";
const TOUCH_DEVICE: &str = "UPDATE devices SET last_used_at = $2 WHERE id = $1";
const REVOKE_SESSION: &str = "UPDATE sessions SET revoked_at = $3, revoked_reason = $4 \
    WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL RETURNING device_id";
const REVOKE_BY_DEVICE: &str = "UPDATE sessions SET revoked_at = $3, revoked_reason = 'remote_logout' \
    WHERE device_id = $2 AND user_id = $1 AND revoked_at IS NULL RETURNING id";
const REVOKE_FOR_REUSE: &str = "UPDATE sessions SET revoked_at = $2, revoked_reason = 'refresh_reused' \
    WHERE id = $1 AND revoked_at IS NULL";
const RECENTLY_REVOKED: &str = "SELECT id, user_id, device_id, revoked_at FROM sessions \
    WHERE revoked_at IS NOT NULL AND revoked_at >= $1 ORDER BY revoked_at, id LIMIT $2";

pub const REVOKED_LIST_LIMIT: i64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeReason {
    Logout,
    RefreshReused,
}

impl RevokeReason {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Logout => "logout",
            Self::RefreshReused => "refresh_reused",
        }
    }
}

pub struct NewSession<'a> {
    pub session_id: Uuid,
    pub device_id: Uuid,
    pub user_id: Uuid,
    pub device: &'a DeviceInfo,
    pub token_hash: &'a [u8],
    pub now: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

/// A device and its one live session, with the first refresh value.
pub async fn create(
    connection: &mut PgConnection,
    new: &NewSession<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(INSERT_DEVICE)
        .bind(new.device_id)
        .bind(new.user_id)
        .bind(&new.device.name)
        .bind(&new.device.platform)
        .bind(&new.device.app_version)
        .bind(new.now)
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT_SESSION)
        .bind(new.session_id)
        .bind(new.user_id)
        .bind(new.device_id)
        .bind(new.now)
        .bind(new.expires_at)
        .bind(new.token_hash)
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT_TOKEN)
        .bind(new.token_hash)
        .bind(new.session_id)
        .bind(new.now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub async fn session_of_token(
    connection: &mut PgConnection,
    token_hash: &[u8],
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(SESSION_OF_TOKEN)
        .bind(token_hash)
        .fetch_optional(connection)
        .await
}

#[derive(Debug, sqlx::FromRow)]
pub struct SessionRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id: Uuid,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub revoked_at: Option<OffsetDateTime>,
    pub current_token_hash: Vec<u8>,
    pub previous_token_hash: Option<Vec<u8>>,
    pub rotated_at: Option<OffsetDateTime>,
    pub two_factor_at: Option<OffsetDateTime>,
}

/// Row lock: two refreshes of one session queue behind each other.
pub async fn lock(
    connection: &mut PgConnection,
    session_id: Uuid,
) -> Result<Option<SessionRow>, sqlx::Error> {
    sqlx::query_as(LOCK_SESSION)
        .bind(session_id)
        .fetch_optional(connection)
        .await
}

pub struct Rotation<'a> {
    pub session: &'a SessionRow,
    pub new_hash: &'a [u8],
    pub now: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

pub async fn rotate(
    connection: &mut PgConnection,
    rotation: &Rotation<'_>,
) -> Result<(), sqlx::Error> {
    let session = rotation.session;
    sqlx::query(MARK_TOKEN_ROTATED)
        .bind(&session.current_token_hash)
        .bind(rotation.now)
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT_TOKEN)
        .bind(rotation.new_hash)
        .bind(session.id)
        .bind(rotation.now)
        .execute(&mut *connection)
        .await?;
    sqlx::query(DELETE_OLD_TOKENS)
        .bind(session.id)
        .bind(rotation.now - Duration::days(ROTATED_TOKEN_KEEP_DAYS))
        .execute(&mut *connection)
        .await?;
    sqlx::query(ROTATE_SESSION)
        .bind(session.id)
        .bind(rotation.new_hash)
        .bind(rotation.now)
        .bind(rotation.expires_at)
        .execute(&mut *connection)
        .await?;
    sqlx::query(TOUCH_DEVICE)
        .bind(session.device_id)
        .bind(rotation.now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Theft: a refresh value was used again after the grace time.
pub async fn revoke_for_reuse(
    connection: &mut PgConnection,
    session_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(REVOKE_FOR_REUSE)
        .bind(session_id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

/// Ends the caller's own session. `Some(device)` only for the call that did it, so the event
/// is written once.
pub async fn revoke_own(
    connection: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    reason: RevokeReason,
    now: OffsetDateTime,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(REVOKE_SESSION)
        .bind(session_id)
        .bind(user_id)
        .bind(now)
        .bind(reason.as_str())
        .fetch_optional(connection)
        .await
}

/// Signs a device of `user_id` out. `None` when the device is not the user's or its session
/// is already over: the same answer for both.
pub async fn revoke_device(
    connection: &mut PgConnection,
    user_id: Uuid,
    device_id: Uuid,
    now: OffsetDateTime,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(REVOKE_BY_DEVICE)
        .bind(user_id)
        .bind(device_id)
        .bind(now)
        .fetch_optional(connection)
        .await
}

/// Records that the live session passed the second factor. `false` when there is no such session.
pub async fn mark_two_factor(
    connection: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(MARK_TWO_FACTOR)
        .bind(session_id)
        .bind(user_id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// `None` when the user has no such live session.
pub async fn passed_two_factor(
    connection: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar(PASSED_TWO_FACTOR)
        .bind(session_id)
        .bind(user_id)
        .fetch_optional(connection)
        .await
}

/// Ends every live session of the user on behalf of an administrator: `(session, device)` of
/// each one ended now.
pub async fn revoke_all(
    connection: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    sqlx::query_as(REVOKE_ALL)
        .bind(user_id)
        .bind(now)
        .fetch_all(connection)
        .await
}

#[derive(Debug, sqlx::FromRow)]
pub struct RevokedSession {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id: Uuid,
    pub revoked_at: OffsetDateTime,
}

pub async fn recently_revoked(
    connection: &mut PgConnection,
    since: OffsetDateTime,
) -> Result<Vec<RevokedSession>, sqlx::Error> {
    sqlx::query_as(RECENTLY_REVOKED)
        .bind(since)
        .bind(REVOKED_LIST_LIMIT)
        .fetch_all(connection)
        .await
}
