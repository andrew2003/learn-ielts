use common::audit::{Code, Fields, Value};
use common::auth::Role;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

const ACCOUNT_LEARNER: &str = "learner";

const INSERT_LEARNER: &str = "INSERT INTO users \
    (id, account_type, email, locale, created_at, updated_at) VALUES ($1, 'learner', $2, $3, $4, $4) \
    ON CONFLICT (email, account_type) DO NOTHING RETURNING id";
const INSERT_ROLE: &str =
    "INSERT INTO user_roles (user_id, account_type, role, created_at) VALUES ($1, $2, $3, $4)";
const SELECT_LEARNER_BY_EMAIL: &str = "SELECT id, account_type, email, display_name, tz, locale, status, version \
    FROM users WHERE email = $1 AND account_type = 'learner'";
const SELECT_STAFF_BY_EMAIL: &str = "SELECT id, account_type, email, display_name, tz, locale, status, version \
    FROM users WHERE email = $1 AND account_type = 'staff'";
const SELECT_BY_ID: &str = "SELECT id, account_type, email, display_name, tz, locale, status, version \
    FROM users WHERE id = $1";
const SELECT_BY_ID_FOR_UPDATE: &str = "SELECT id, account_type, email, display_name, tz, locale, status, version \
    FROM users WHERE id = $1 FOR UPDATE";
const SELECT_ROLES: &str = "SELECT role FROM user_roles WHERE user_id = $1 ORDER BY role";
const IS_ACTIVE_ADMIN: &str = "SELECT EXISTS (SELECT 1 FROM users u \
    JOIN user_roles r ON r.user_id = u.id AND r.role = 'admin' \
    WHERE u.id = $1 AND u.account_type = 'staff' AND u.status = 'active')";
const TIMEZONE_EXISTS: &str = "SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)";
const UPDATE_PROFILE: &str = "UPDATE users SET display_name = $2, tz = $3, locale = $4, \
    version = version + 1, updated_at = $5 WHERE id = $1";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRecord {
    pub id: Uuid,
    pub account_type: String,
    pub email: String,
    pub display_name: Option<String>,
    pub tz: String,
    pub locale: String,
    pub status: String,
    pub version: i32,
}

impl UserRecord {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    pub fn is_staff(&self) -> bool {
        self.account_type == "staff"
    }
}

/// The learner account of `email`, made if it does not exist. Two parallel calls for a new
/// address make one account: the second insert waits for the first and then does nothing.
/// The flag is true only for the call that made the account (it also gets the `learner` role).
pub async fn find_or_create_learner(
    connection: &mut PgConnection,
    new_id: Uuid,
    email: &str,
    locale: &str,
    now: OffsetDateTime,
) -> Result<(UserRecord, bool), sqlx::Error> {
    let inserted: Option<Uuid> = sqlx::query_scalar(INSERT_LEARNER)
        .bind(new_id)
        .bind(email)
        .bind(locale)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    if let Some(id) = inserted {
        sqlx::query(INSERT_ROLE)
            .bind(id)
            .bind(ACCOUNT_LEARNER)
            .bind(Role::Learner.as_str())
            .bind(now)
            .execute(&mut *connection)
            .await?;
    }
    let user: UserRecord = sqlx::query_as(SELECT_LEARNER_BY_EMAIL)
        .bind(email)
        .fetch_one(&mut *connection)
        .await?;
    Ok((user, inserted.is_some()))
}

/// The staff account of `email`. Only a server command makes one; signing in never does.
pub async fn find_staff(
    connection: &mut PgConnection,
    email: &str,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as(SELECT_STAFF_BY_EMAIL)
        .bind(email)
        .fetch_optional(connection)
        .await
}

pub async fn get(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as(SELECT_BY_ID)
        .bind(id)
        .fetch_optional(connection)
        .await
}

pub async fn get_for_update(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Option<UserRecord>, sqlx::Error> {
    sqlx::query_as(SELECT_BY_ID_FOR_UPDATE)
        .bind(id)
        .fetch_optional(connection)
        .await
}

pub async fn roles_of(connection: &mut PgConnection, id: Uuid) -> Result<Vec<Role>, sqlx::Error> {
    let names: Vec<String> = sqlx::query_scalar(SELECT_ROLES)
        .bind(id)
        .fetch_all(connection)
        .await?;
    Ok(names.iter().filter_map(|name| Role::parse(name)).collect())
}

/// A set of roles as the audit log keeps it.
pub fn roles_kept(roles: &[Role]) -> Fields {
    let codes = roles
        .iter()
        .filter_map(|role| Code::new(role.as_str()).map(Value::Code))
        .collect();
    vec![("roles", Value::List(codes))]
}

pub async fn is_active_admin(connection: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(IS_ACTIVE_ADMIN)
        .bind(id)
        .fetch_one(connection)
        .await
}

pub async fn timezone_exists(
    connection: &mut PgConnection,
    name: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(TIMEZONE_EXISTS)
        .bind(name)
        .fetch_one(connection)
        .await
}

pub struct ProfileChange<'a> {
    pub display_name: Option<&'a str>,
    pub tz: &'a str,
    pub locale: &'a str,
}

/// Writes the three profile columns and moves the version by one.
pub async fn update_profile(
    connection: &mut PgConnection,
    id: Uuid,
    change: &ProfileChange<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(UPDATE_PROFILE)
        .bind(id)
        .bind(change.display_name)
        .bind(change.tz)
        .bind(change.locale)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}
