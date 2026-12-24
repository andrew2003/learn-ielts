//! Planned and delivered notifications, their settings and the schedule of checks. Every query
//! on one learner's rows carries `user_id`.

use serde_json::Value;
use sqlx::{PgConnection, Row};
use time::{OffsetDateTime, Time};
use uuid::Uuid;

use super::StoreError;

pub const STUDY: &str = "study";
pub const CONTENT: &str = "content";
pub const ACCOUNT: &str = "account";
pub const COMEBACK: &str = "COMEBACK";
pub const STREAK_AT_RISK: &str = "STREAK_AT_RISK";

/// A notification to plan. `dedupe_key` makes planning it twice one row.
#[derive(Debug, Clone)]
pub struct New<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub group: &'a str,
    pub kind: &'a str,
    pub params: Value,
    pub screen: &'a str,
    pub target_id: Option<Uuid>,
    pub dedupe_key: String,
    pub deliver_at: OffsetDateTime,
}

pub async fn insert(
    conn: &mut PgConnection,
    new: &New<'_>,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO notifications (id, user_id, group_name, kind, params, screen, target_id, \
         dedupe_key, deliver_at, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (user_id, dedupe_key) DO NOTHING",
    )
    .bind(new.id)
    .bind(new.user_id)
    .bind(new.group)
    .bind(new.kind)
    .bind(&new.params)
    .bind(new.screen)
    .bind(new.target_id)
    .bind(&new.dedupe_key)
    .bind(new.deliver_at)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The quiet hours and the channel choices of a learner; `None` when they chose nothing.
#[derive(Debug, Clone)]
pub struct Settings {
    pub groups: Option<Value>,
    pub quiet_start: Time,
    pub quiet_end: Time,
}

impl Settings {
    /// A group is off when the learner switched every channel of it off.
    pub fn switched_off(settings: Option<&Self>, group: &str) -> bool {
        settings
            .and_then(|settings| settings.groups.as_ref())
            .and_then(Value::as_array)
            .and_then(|groups| groups.iter().find(|entry| entry["group"] == group))
            .and_then(|entry| entry["channels"].as_object())
            .is_some_and(|channels| channels.values().all(|on| on == false))
    }
}

pub async fn settings(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<Settings>, StoreError> {
    let row = sqlx::query(
        "SELECT groups, quiet_start, quiet_end FROM notification_settings WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(Settings {
            groups: row.try_get("groups")?,
            quiet_start: row.try_get("quiet_start")?,
            quiet_end: row.try_get("quiet_end")?,
        })
    })
    .transpose()
}

/// Gives every learner this service knows a place in the schedule.
pub async fn seed_schedule(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    limit: i64,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO notify_schedule (user_id, next_check_at, first_seen_at) \
         SELECT p.user_id, $1, $1 FROM learner_profiles p WHERE NOT EXISTS \
          (SELECT 1 FROM notify_schedule s WHERE s.user_id = p.user_id) \
         LIMIT $2 ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(now)
    .bind(limit)
    .execute(conn)
    .await?;
    Ok(())
}

/// Takes the learners to look at now and puts their next check at `lease`, so another
/// instance leaves them alone. A crash lets the lease run out.
pub async fn claim_due(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    limit: i64,
) -> Result<Vec<(Uuid, OffsetDateTime)>, StoreError> {
    let rows = sqlx::query(
        "UPDATE notify_schedule SET next_check_at = $2 WHERE user_id IN \
          (SELECT user_id FROM notify_schedule WHERE next_check_at <= $1 \
            ORDER BY next_check_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         RETURNING user_id, first_seen_at",
    )
    .bind(now)
    .bind(lease)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("user_id")?, row.try_get("first_seen_at")?)))
        .collect()
}

/// Sets the next check, unless something asked for an earlier look while this one ran.
pub async fn set_next_check(
    conn: &mut PgConnection,
    user_id: Uuid,
    lease: OffsetDateTime,
    next: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE notify_schedule SET next_check_at = $3 \
         WHERE user_id = $1 AND next_check_at = $2",
    )
    .bind(user_id)
    .bind(lease)
    .bind(next)
    .execute(conn)
    .await?;
    Ok(())
}

/// Looks at the learner again at the next tick.
pub async fn check_now(conn: &mut PgConnection, user_id: Uuid) -> Result<(), StoreError> {
    sqlx::query("UPDATE notify_schedule SET next_check_at = 'epoch' WHERE user_id = $1")
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// Whether a study notification delivered before `before` came after the learner last opened
/// one. A comeback notice starts the count again.
pub async fn unopened_since(
    conn: &mut PgConnection,
    user_id: Uuid,
    before: OffsetDateTime,
) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notifications n WHERE n.user_id = $1 \
          AND n.group_name = 'study' AND n.delivered_at <= $2 AND n.delivered_at > COALESCE( \
           (SELECT max(CASE WHEN m.kind = $3 THEN GREATEST(m.delivered_at, m.read_at) \
                       ELSE m.read_at END) FROM notifications m WHERE m.user_id = $1), \
           '-infinity'))",
    )
    .bind(user_id)
    .bind(before)
    .bind(COMEBACK)
    .fetch_one(conn)
    .await?)
}

/// Study notifications delivered inside `[from, to)`.
pub async fn study_sent_between(
    conn: &mut PgConnection,
    user_id: Uuid,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<i64, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND group_name = 'study' \
         AND delivered_at >= $2 AND delivered_at < $3",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_one(conn)
    .await?)
}

/// Learners with something due, the longest waiting first.
pub async fn users_with_due(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Uuid>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM notifications WHERE delivered_at IS NULL AND cancelled_at IS NULL \
         AND deliver_at <= $1 GROUP BY user_id ORDER BY min(deliver_at) LIMIT $2",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(conn)
    .await?)
}

/// `false` when another instance is delivering to this learner.
pub async fn try_lock_delivery(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtext('learning.notify'), hashtext($1::uuid::text))",
    )
    .bind(user_id)
    .fetch_one(conn)
    .await?)
}

pub struct DueRow {
    pub id: Uuid,
    pub group: String,
    pub kind: String,
}

pub async fn lock_due(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<DueRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, group_name, kind FROM notifications WHERE user_id = $1 \
         AND delivered_at IS NULL AND cancelled_at IS NULL AND deliver_at <= $2 ORDER BY deliver_at, created_at, id \
         LIMIT $3 FOR UPDATE SKIP LOCKED",
    )
    .bind(user_id)
    .bind(now)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(DueRow {
                id: row.try_get("id")?,
                group: row.try_get("group_name")?,
                kind: row.try_get("kind")?,
            })
        })
        .collect()
}

pub async fn set_delivered(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE notifications SET delivered_at = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(id)
        .bind(now)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn set_cancelled(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE notifications SET cancelled_at = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(id)
        .bind(now)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn postpone(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    until: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE notifications SET deliver_at = $3 WHERE user_id = $1 AND id = $2")
        .bind(user_id)
        .bind(id)
        .bind(until)
        .execute(conn)
        .await?;
    Ok(())
}

/// Cancels every study reminder that has not been sent.
pub async fn cancel_waiting_study(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE notifications SET cancelled_at = $2 WHERE user_id = $1 AND group_name = 'study' \
         AND delivered_at IS NULL AND cancelled_at IS NULL",
    )
    .bind(user_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Marks a delivered notification of the caller as opened and answers what a copy needs.
pub async fn open_delivered(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<Option<(String, String, Value, String, Option<Uuid>)>, StoreError> {
    let row = sqlx::query(
        "UPDATE notifications SET read_at = COALESCE(read_at, $3) \
         WHERE user_id = $1 AND id = $2 AND delivered_at IS NOT NULL \
         RETURNING group_name, kind, params, screen, target_id",
    )
    .bind(user_id)
    .bind(id)
    .bind(now)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("group_name")?,
            row.try_get("kind")?,
            row.try_get("params")?,
            row.try_get("screen")?,
            row.try_get("target_id")?,
        ))
    })
    .transpose()
}
