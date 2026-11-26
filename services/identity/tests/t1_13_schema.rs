#![cfg(test)]

mod support;

use std::path::Path;

use common::db::lint::check_services_folder;
use common::db::{Service, run_service_migrations};
use sqlx::PgPool;
use support::Harness;
use uuid::Uuid;

const TABLES: [&str; 7] = [
    "users",
    "user_roles",
    "devices",
    "sessions",
    "refresh_tokens",
    "otp_codes",
    "idempotency_keys",
];

fn sqlstate(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|db_error| db_error.code().map(|code| code.into_owned()))
}

async fn insert_user(pool: &PgPool, email: &str, account_type: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, account_type, email, created_at, updated_at) VALUES ($1, $2, $3, now(), now())",
    )
    .bind(id)
    .bind(account_type)
    .bind(email)
    .execute(pool)
    .await?;
    Ok(id)
}

async fn insert_role(
    pool: &PgPool,
    user: Uuid,
    account_type: &str,
    role: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_roles (user_id, account_type, role, created_at) VALUES ($1, $2, $3, now())",
    )
    .bind(user)
    .bind(account_type)
    .bind(role)
    .execute(pool)
    .await
    .map(|_| ())
}

#[tokio::test]
async fn t1_13_migration_twice_changes_nothing() {
    let harness = Harness::new().await;
    for table in TABLES {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(format!("identity.{table}"))
            .fetch_one(&harness.pool)
            .await
            .unwrap();
        assert!(exists, "{table}");
    }
    let applied = run_service_migrations(&harness.pool, &identity::migrator())
        .await
        .unwrap();
    assert_eq!(applied, 0, "the second run applies nothing");
    let shared = run_service_migrations(&harness.pool, &identity::migrator())
        .await
        .unwrap();
    assert_eq!(shared, 0);
    let events: bool =
        sqlx::query_scalar("SELECT to_regclass('identity.outbox_events') IS NOT NULL")
            .fetch_one(&harness.pool)
            .await
            .unwrap();
    assert!(events, "the shared event tables are there too");
}

#[test]
fn t1_13_migration_files_pass_the_lint() {
    let services = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let violations = check_services_folder(&services).unwrap();
    assert!(violations.is_empty(), "{violations:?}");
    let own = Service::Identity.migrations_dir_name();
    assert!(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("migrations")
            .read_dir()
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with("_identity_schema.sql")),
        "{own} has its schema migration"
    );
}

#[tokio::test]
async fn t1_13_learner_cannot_get_staff_role() {
    let harness = Harness::new().await;
    let pool = &harness.pool;
    let learner = insert_user(pool, "a@b.test", "learner").await.unwrap();
    let staff = insert_user(pool, "a@b.test", "staff").await.unwrap();

    let admin_for_learner = insert_role(pool, learner, "learner", "admin").await;
    assert_eq!(
        sqlstate(&admin_for_learner.unwrap_err()).as_deref(),
        Some("23514")
    );
    let learner_for_staff = insert_role(pool, staff, "staff", "learner").await;
    assert_eq!(
        sqlstate(&learner_for_staff.unwrap_err()).as_deref(),
        Some("23514")
    );
    let wrong_type = insert_role(pool, learner, "staff", "admin").await;
    assert_eq!(
        sqlstate(&wrong_type.unwrap_err()).as_deref(),
        Some("23503"),
        "type must match the account"
    );

    insert_role(pool, learner, "learner", "learner")
        .await
        .unwrap();
    insert_role(pool, staff, "staff", "admin").await.unwrap();
    insert_role(pool, staff, "staff", "moderator")
        .await
        .unwrap();

    let twice = insert_user(pool, "a@b.test", "learner").await;
    assert_eq!(sqlstate(&twice.unwrap_err()).as_deref(), Some("23505"));
    let upper = insert_user(pool, "A@b.test", "learner").await;
    assert_eq!(sqlstate(&upper.unwrap_err()).as_deref(), Some("23514"));
    let padded = insert_user(pool, " c@b.test", "learner").await;
    assert_eq!(sqlstate(&padded.unwrap_err()).as_deref(), Some("23514"));
}

#[tokio::test]
async fn t1_13_one_live_session_per_device() {
    let harness = Harness::new().await;
    let user = insert_user(&harness.pool, "a@b.test", "learner")
        .await
        .unwrap();
    let caller = harness.seed_device(user, "Phone", harness.now()).await;
    let second = sqlx::query(
        "INSERT INTO sessions (id, user_id, device_id, created_at, last_refreshed_at, expires_at, current_token_hash) \
         VALUES ($1, $2, $3, now(), now(), now(), $4)",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .bind(caller.device_id)
    .bind(vec![1u8, 2, 3])
    .execute(&harness.pool)
    .await;
    assert_eq!(sqlstate(&second.unwrap_err()).as_deref(), Some("23505"));
}

#[tokio::test]
async fn t1_13_otp_attempts_cannot_pass_five() {
    let harness = Harness::new().await;
    let insert = |attempts: i32| {
        sqlx::query(
            "INSERT INTO otp_codes (challenge_id, email, locale, code_hmac, created_at, expires_at, attempts) \
             VALUES ($1, 'a@b.test', 'en', $2, now(), now(), $3)",
        )
        .bind(Uuid::now_v7())
        .bind(vec![0u8])
        .bind(attempts)
        .execute(&harness.pool)
    };
    insert(5).await.unwrap();
    assert_eq!(
        sqlstate(&insert(6).await.unwrap_err()).as_deref(),
        Some("23514")
    );
}
