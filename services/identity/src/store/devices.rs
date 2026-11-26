use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Devices whose session is live, newest use first. The page starts after the cursor.
const LIST_FIRST: &str = "SELECT d.id, d.name, d.platform, d.app_version, d.created_at, d.last_used_at \
    FROM devices d JOIN sessions s ON s.device_id = d.id \
    WHERE d.user_id = $1 AND s.revoked_at IS NULL AND s.expires_at > $2 \
    ORDER BY d.last_used_at DESC, d.id DESC LIMIT $3";
const LIST_AFTER: &str = "SELECT d.id, d.name, d.platform, d.app_version, d.created_at, d.last_used_at \
    FROM devices d JOIN sessions s ON s.device_id = d.id \
    WHERE d.user_id = $1 AND s.revoked_at IS NULL AND s.expires_at > $2 \
      AND (d.last_used_at, d.id) < ($4, $5) \
    ORDER BY d.last_used_at DESC, d.id DESC LIMIT $3";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DeviceRow {
    pub id: Uuid,
    pub name: String,
    pub platform: String,
    pub app_version: String,
    pub created_at: OffsetDateTime,
    pub last_used_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy)]
pub struct After {
    pub last_used_at: OffsetDateTime,
    pub id: Uuid,
}

/// At most `limit` devices of `user_id` with a live session.
pub async fn list_live(
    connection: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
    limit: i64,
    after: Option<After>,
) -> Result<Vec<DeviceRow>, sqlx::Error> {
    match after {
        None => {
            sqlx::query_as(LIST_FIRST)
                .bind(user_id)
                .bind(now)
                .bind(limit)
                .fetch_all(connection)
                .await
        }
        Some(cursor) => {
            sqlx::query_as(LIST_AFTER)
                .bind(user_id)
                .bind(now)
                .bind(limit)
                .bind(cursor.last_used_at)
                .bind(cursor.id)
                .fetch_all(connection)
                .await
        }
    }
}
