//! Accounts as an administrator sees them: account facts, never anything a person wrote or said.

use common::audit::Cursor;
use common::auth::Role;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// One statement gives a whole page: roles, groups and device facts come with each row.
const SEARCH: &str = "SELECT u.id, u.email, u.display_name, u.account_type, u.status, \
    u.created_at, u.locked_reason, \
    ARRAY(SELECT r.role FROM user_roles r WHERE r.user_id = u.id ORDER BY r.role) AS roles, \
    ARRAY(SELECT m.group_id FROM user_groups m JOIN groups g ON g.id = m.group_id \
          WHERE m.user_id = u.id ORDER BY lower(g.name), g.id) AS group_ids, \
    ARRAY(SELECT g.name FROM user_groups m JOIN groups g ON g.id = m.group_id \
          WHERE m.user_id = u.id ORDER BY lower(g.name), g.id) AS group_names, \
    ARRAY(SELECT m.expires_at FROM user_groups m JOIN groups g ON g.id = m.group_id \
          WHERE m.user_id = u.id ORDER BY lower(g.name), g.id) AS group_expiries, \
    (SELECT max(d.last_used_at) FROM devices d WHERE d.user_id = u.id) AS last_seen_at, \
    (SELECT count(*) FROM sessions s WHERE s.user_id = u.id AND s.revoked_at IS NULL \
        AND s.expires_at > $1) AS devices, \
    EXISTS (SELECT 1 FROM staff_totp t WHERE t.user_id = u.id AND t.enabled_at IS NOT NULL) \
        AS two_factor_enabled \
    FROM users u \
    WHERE ($2::uuid IS NULL OR u.id = $2) \
      AND ($3::text IS NULL OR lower(u.email) LIKE $3 OR lower(u.display_name) LIKE $3) \
      AND ($4::text IS NULL OR EXISTS (SELECT 1 FROM user_roles r \
           WHERE r.user_id = u.id AND r.role = $4)) \
      AND ($5::boolean IS NULL OR (u.status = 'locked') = $5) \
      AND ($6::uuid IS NULL OR EXISTS (SELECT 1 FROM user_groups m \
           WHERE m.user_id = u.id AND m.group_id = $6)) \
      AND ($7::timestamptz IS NULL OR (u.created_at, u.id) < ($7, $8)) \
    ORDER BY u.created_at DESC, u.id DESC LIMIT $9";
/// Held by every change that could take the last administrator away, until its transaction ends.
const LOCK_ADMINS: &str = "SELECT pg_advisory_xact_lock(hashtext('identity.admins'))";
const COUNT_ACTIVE_ADMINS: &str = "SELECT count(*) FROM users u \
    JOIN user_roles r ON r.user_id = u.id AND r.role = 'admin' \
    WHERE u.account_type = 'staff' AND u.status = 'active'";
const LOCK_USER: &str = "UPDATE users SET status = 'locked', locked_reason = $2, updated_at = $3 \
    WHERE id = $1 AND status = 'active'";
const UNLOCK_USER: &str = "UPDATE users SET status = 'active', locked_reason = NULL, \
    updated_at = $2 WHERE id = $1 AND status = 'locked'";
const DELETE_ROLES: &str = "DELETE FROM user_roles WHERE user_id = $1";
const INSERT_ROLES: &str = "INSERT INTO user_roles (user_id, account_type, role, created_at) \
    SELECT $1, $2, *, $4 FROM UNNEST($3::text[])";
const EXISTS: &str = "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)";

#[derive(Debug, Default, Clone)]
pub struct UserFilter {
    pub id: Option<Uuid>,
    /// Start of the email or the name, lower case, as typed.
    pub prefix: Option<String>,
    pub role: Option<Role>,
    pub locked: Option<bool>,
    pub group_id: Option<Uuid>,
    pub after: Option<Cursor>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AccountRow {
    pub id: Uuid,
    pub email: String,
    pub display_name: Option<String>,
    pub account_type: String,
    pub status: String,
    pub created_at: OffsetDateTime,
    pub locked_reason: Option<String>,
    pub roles: Vec<String>,
    pub group_ids: Vec<Uuid>,
    pub group_names: Vec<String>,
    pub group_expiries: Vec<Option<OffsetDateTime>>,
    pub last_seen_at: Option<OffsetDateTime>,
    pub devices: i64,
    pub two_factor_enabled: bool,
}

/// A `LIKE` pattern that matches text starting with `prefix`, taken literally.
fn starts_with(prefix: &str) -> String {
    let mut pattern = String::with_capacity(prefix.len() + 1);
    for c in prefix.to_lowercase().chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// Newest accounts first.
pub async fn search(
    connection: &mut PgConnection,
    filter: &UserFilter,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<AccountRow>, sqlx::Error> {
    let (after_at, after_id) = filter.after.unzip();
    sqlx::query_as(SEARCH)
        .bind(now)
        .bind(filter.id)
        .bind(filter.prefix.as_deref().map(starts_with))
        .bind(filter.role.map(Role::as_str))
        .bind(filter.locked)
        .bind(filter.group_id)
        .bind(after_at)
        .bind(after_id)
        .bind(limit)
        .fetch_all(connection)
        .await
}

pub async fn find(
    connection: &mut PgConnection,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<Option<AccountRow>, sqlx::Error> {
    let filter = UserFilter {
        id: Some(id),
        ..UserFilter::default()
    };
    Ok(search(connection, &filter, now, 1).await?.pop())
}

pub async fn lock_admins(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(LOCK_ADMINS).execute(connection).await?;
    Ok(())
}

/// Administrators who can sign in right now.
pub async fn count_active_admins(connection: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(COUNT_ACTIVE_ADMINS)
        .fetch_one(connection)
        .await
}

/// `false` when the account was not active: a locked one stays locked, one that waits for
/// deletion keeps that state.
pub async fn lock(
    connection: &mut PgConnection,
    id: Uuid,
    reason: &str,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(LOCK_USER)
        .bind(id)
        .bind(reason)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn unlock(
    connection: &mut PgConnection,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(UNLOCK_USER)
        .bind(id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn replace_roles(
    connection: &mut PgConnection,
    id: Uuid,
    account_type: &str,
    roles: &[Role],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let names: Vec<&str> = roles.iter().map(|role| role.as_str()).collect();
    sqlx::query(DELETE_ROLES)
        .bind(id)
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT_ROLES)
        .bind(id)
        .bind(account_type)
        .bind(names)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn exists(connection: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(EXISTS)
        .bind(id)
        .fetch_one(connection)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_text_is_taken_literally() {
        assert_eq!(starts_with("An_"), "an\\_%");
        assert_eq!(starts_with("100%\\"), "100\\%\\\\%");
    }
}
