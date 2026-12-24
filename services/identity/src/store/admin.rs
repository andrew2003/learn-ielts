//! Account writes of the commands run on the server.

use common::auth::Role;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

const INSERT_STAFF: &str = "INSERT INTO users \
    (id, account_type, email, created_at, updated_at) VALUES ($1, 'staff', $2, $3, $3) \
    ON CONFLICT (email, account_type) DO NOTHING";
const INSERT_ROLE: &str =
    "INSERT INTO user_roles (user_id, account_type, role, created_at) VALUES ($1, 'staff', $2, $3)";

/// A staff account without a role. `false` when the email already has one.
pub async fn insert_staff(
    connection: &mut PgConnection,
    id: Uuid,
    email: &str,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(INSERT_STAFF)
        .bind(id)
        .bind(email)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn add_staff_role(
    connection: &mut PgConnection,
    id: Uuid,
    role: Role,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(INSERT_ROLE)
        .bind(id)
        .bind(role.as_str())
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}
