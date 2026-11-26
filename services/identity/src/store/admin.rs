use common::auth::Role;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

const INSERT_STAFF: &str = "INSERT INTO users \
    (id, account_type, email, created_at, updated_at) VALUES ($1, 'staff', $2, $3, $3) \
    ON CONFLICT (email, account_type) DO NOTHING RETURNING id";
const SELECT_STAFF: &str = "SELECT id FROM users WHERE email = $1 AND account_type = 'staff'";
const INSERT_ROLE: &str =
    "INSERT INTO user_roles (user_id, account_type, role, created_at) VALUES ($1, 'staff', $2, $3)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminOutcome {
    Created(Uuid),
    AlreadyExists(Uuid),
}

/// A staff account with the `admin` role, in one transaction. The same email again changes nothing.
pub async fn create_admin(
    pool: &PgPool,
    new_id: Uuid,
    email: &str,
    now: OffsetDateTime,
) -> Result<AdminOutcome, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let inserted: Option<Uuid> = sqlx::query_scalar(INSERT_STAFF)
        .bind(new_id)
        .bind(email)
        .bind(now)
        .fetch_optional(&mut *transaction)
        .await?;
    let outcome = match inserted {
        Some(id) => {
            sqlx::query(INSERT_ROLE)
                .bind(id)
                .bind(Role::Admin.as_str())
                .bind(now)
                .execute(&mut *transaction)
                .await?;
            AdminOutcome::Created(id)
        }
        None => {
            let id: Uuid = sqlx::query_scalar(SELECT_STAFF)
                .bind(email)
                .fetch_one(&mut *transaction)
                .await?;
            AdminOutcome::AlreadyExists(id)
        }
    };
    transaction.commit().await?;
    Ok(outcome)
}
