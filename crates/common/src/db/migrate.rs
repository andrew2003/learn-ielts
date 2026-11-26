use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migrator};

#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("migration {version} was applied before and its file has changed")]
    ChecksumMismatch { version: i64 },
    #[error("migration failed: {0}")]
    Migrate(MigrateError),
    #[error("database error while migrating: {0}")]
    Database(#[from] sqlx::Error),
}

impl From<MigrateError> for MigrationError {
    fn from(error: MigrateError) -> Self {
        match error {
            MigrateError::VersionMismatch(version) => Self::ChecksumMismatch { version },
            other => Self::Migrate(other),
        }
    }
}

const TRACKING_TABLE_EXISTS: &str = "SELECT to_regclass(format('%I', $1::text)) IS NOT NULL";
const COUNT_APPLIED: &str = "SELECT format('SELECT count(*) FROM %I', $1::text)";

/// Rows of the migrator's tracking table (0 while the table does not exist yet).
async fn count_applied(pool: &PgPool, migrator: &Migrator) -> Result<i64, sqlx::Error> {
    let table: &str = &migrator.table_name;
    let exists: bool = sqlx::query_scalar(TRACKING_TABLE_EXISTS)
        .bind(table)
        .fetch_one(pool)
        .await?;
    if !exists {
        return Ok(0);
    }
    let statement: String = sqlx::query_scalar(COUNT_APPLIED)
        .bind(table)
        .fetch_one(pool)
        .await?;
    // Built by Postgres `format('%I')` from the migrator's own table name.
    sqlx::query_scalar(sqlx::AssertSqlSafe(statement))
        .fetch_one(pool)
        .await
}

/// Runs `migrator` with the pool's account, so the service owns what it creates. The tracking
/// table lives in the first schema of the pool's search path. Each migration is one transaction.
/// Returns how many migrations this call applied.
pub async fn run_migrations(pool: &PgPool, migrator: &Migrator) -> Result<usize, MigrationError> {
    let before = count_applied(pool, migrator).await?;
    migrator.run(pool).await?;
    let after = count_applied(pool, migrator).await?;
    Ok(usize::try_from(after - before).unwrap_or(0))
}

const SHARED_TRACKING_TABLE: &str = "_common_migrations";
static SHARED_MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// The tables every service schema gets (outbox, processed events, dead letters). They live in
/// `crates/common/migrations` only and are tracked apart from the service's own migrations.
pub fn shared_migrator() -> Migrator {
    let mut migrator = Migrator::with_migrations(SHARED_MIGRATIONS.migrations.to_vec());
    migrator.dangerous_set_table_name(SHARED_TRACKING_TABLE);
    migrator
}

/// Applies the shared tables, then the service's own migrations. Returns how many of the
/// service's own migrations this call applied.
pub async fn run_service_migrations(
    pool: &PgPool,
    service_migrator: &Migrator,
) -> Result<usize, MigrationError> {
    run_migrations(pool, &shared_migrator()).await?;
    run_migrations(pool, service_migrator).await
}
