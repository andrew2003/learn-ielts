use common::audit::Code;
use sqlx::PgConnection;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::groups::{Flags, Limits};

const LIST: &str = "SELECT g.id, g.name, g.limits, g.flags, \
    (SELECT count(*) FROM user_groups m WHERE m.group_id = g.id) AS member_count \
    FROM groups g ORDER BY lower(g.name), g.id LIMIT $1";
const SELECT: &str = "SELECT g.id, g.name, g.limits, g.flags, \
    (SELECT count(*) FROM user_groups m WHERE m.group_id = g.id) AS member_count \
    FROM groups g WHERE g.id = $1";
/// Held while groups are counted and added, and while one is changed or removed.
const LOCK_GROUPS: &str = "SELECT pg_advisory_xact_lock(hashtext('identity.groups'))";
const COUNT: &str = "SELECT count(*) FROM groups";
const INSERT: &str = "INSERT INTO groups (id, name, limits, flags, created_at, updated_at) \
    VALUES ($1, $2, $3, $4, $5, $5)";
const UPDATE: &str =
    "UPDATE groups SET name = $2, limits = $3, flags = $4, updated_at = $5 WHERE id = $1";
const DELETE: &str = "DELETE FROM groups WHERE id = $1";
const NAMES: &str = "SELECT id, name FROM groups WHERE id = ANY($1)";
const OF_USER: &str = "SELECT g.id, g.name, m.expires_at FROM user_groups m \
    JOIN groups g ON g.id = m.group_id WHERE m.user_id = $1 ORDER BY lower(g.name), g.id";
const ACTIVE_NAMES: &str = "SELECT g.name FROM user_groups m JOIN groups g ON g.id = m.group_id \
    WHERE m.user_id = $1 AND (m.expires_at IS NULL OR m.expires_at > $2) \
    ORDER BY lower(g.name), g.id";
const ACTIVE_GRANTS: &str = "SELECT g.limits, g.flags FROM user_groups m \
    JOIN groups g ON g.id = m.group_id \
    WHERE m.user_id = $1 AND (m.expires_at IS NULL OR m.expires_at > $2)";
const CLEAR_USER: &str = "DELETE FROM user_groups WHERE user_id = $1";
const ADD_MEMBER: &str =
    "INSERT INTO user_groups (user_id, group_id, expires_at) VALUES ($1, $2, $3)";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GroupRow {
    pub id: Uuid,
    pub name: String,
    pub limits: Json<Limits>,
    pub flags: Json<Flags>,
    pub member_count: i64,
}

pub async fn list(
    connection: &mut PgConnection,
    limit: usize,
) -> Result<Vec<GroupRow>, sqlx::Error> {
    sqlx::query_as(LIST)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(connection)
        .await
}

pub async fn get(connection: &mut PgConnection, id: Uuid) -> Result<Option<GroupRow>, sqlx::Error> {
    sqlx::query_as(SELECT)
        .bind(id)
        .fetch_optional(connection)
        .await
}

pub async fn lock(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(LOCK_GROUPS).execute(connection).await?;
    Ok(())
}

pub async fn count(connection: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(COUNT).fetch_one(connection).await
}

pub struct GroupValues<'a> {
    pub name: &'a str,
    pub limits: Limits,
    pub flags: &'a Flags,
}

pub async fn insert(
    connection: &mut PgConnection,
    id: Uuid,
    values: &GroupValues<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    write(connection, INSERT, id, values, now).await
}

pub async fn update(
    connection: &mut PgConnection,
    id: Uuid,
    values: &GroupValues<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    write(connection, UPDATE, id, values, now).await
}

async fn write(
    connection: &mut PgConnection,
    statement: &'static str,
    id: Uuid,
    values: &GroupValues<'_>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(statement)
        .bind(id)
        .bind(values.name)
        .bind(Json(values.limits))
        .bind(Json(values.flags))
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn delete(connection: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(DELETE).bind(id).execute(connection).await?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Membership {
    pub id: Uuid,
    pub name: String,
    pub expires_at: Option<OffsetDateTime>,
}

/// Every group of the user, expired ones included.
pub async fn of_user(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Membership>, sqlx::Error> {
    sqlx::query_as(OF_USER)
        .bind(user_id)
        .fetch_all(connection)
        .await
}

/// Names of the groups that count at `now`.
pub async fn active_names(
    connection: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(ACTIVE_NAMES)
        .bind(user_id)
        .bind(now)
        .fetch_all(connection)
        .await
}

/// Limits and flags of each group that counts at `now`.
pub async fn active_grants(
    connection: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<(Limits, Flags)>, sqlx::Error> {
    let rows: Vec<(Json<Limits>, Json<Flags>)> = sqlx::query_as(ACTIVE_GRANTS)
        .bind(user_id)
        .bind(now)
        .fetch_all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(limits, flags)| (limits.0, flags.0))
        .collect())
}

pub async fn names(
    connection: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(NAMES).bind(ids).fetch_all(connection).await
}

/// Replaces the memberships of one user.
pub async fn set_for_user(
    connection: &mut PgConnection,
    user_id: Uuid,
    groups: &[(Uuid, Option<OffsetDateTime>)],
) -> Result<(), sqlx::Error> {
    sqlx::query(CLEAR_USER)
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    for (group_id, expires_at) in groups {
        sqlx::query(ADD_MEMBER)
            .bind(user_id)
            .bind(group_id)
            .bind(expires_at)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

/// How a group is named in the audit log: by its name when that is a plain identifier, else by
/// its id, so that no free text enters.
pub fn audit_name(id: Uuid, name: &str) -> common::audit::Value {
    match Code::new(name) {
        Some(code) => common::audit::Value::Code(code),
        None => common::audit::Value::Id(id),
    }
}
