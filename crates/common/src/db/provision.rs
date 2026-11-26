use std::fmt;

use sqlx::{Connection, PgConnection, Postgres, Transaction};

use super::Service;

#[derive(Clone)]
pub struct ServiceCredential {
    pub service: Service,
    pub password: String,
}

impl ServiceCredential {
    /// The fixed local development password `<account>_dev`.
    pub fn development(service: Service) -> Self {
        Self {
            service,
            password: format!("{}_dev", service.account()),
        }
    }

    pub fn development_for_all() -> Vec<Self> {
        Service::all().into_iter().map(Self::development).collect()
    }
}

impl fmt::Debug for ServiceCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceCredential")
            .field("service", &self.service)
            .field("password", &"<hidden>")
            .finish()
    }
}

pub struct ProvisionRequest<'a> {
    /// The database the admin connection is connected to.
    pub database: &'a str,
    /// Put in front of every account name. Empty in production.
    pub role_prefix: &'a str,
    pub credentials: &'a [ServiceCredential],
}

#[derive(Debug, thiserror::Error)]
pub enum ProvisionError {
    #[error(
        "role prefix must be lower-case letters, digits and underscores, at most {MAX_ROLE_PREFIX_LEN} long"
    )]
    InvalidRolePrefix,
    #[error("database error while provisioning: {0}")]
    Database(#[from] sqlx::Error),
}

/// Same key for every caller: parallel starts and parallel tests queue instead of racing.
const PROVISION_LOCK_KEY: i64 = 0x6c69_6573_5f70_7276;
const MAX_ROLE_PREFIX_LEN: usize = 24;

/// Statements are built by the server with `format('%I', ...)` and `format('%L', ...)`, so names
/// and passwords are quoted by Postgres itself and cannot change the shape of a statement.
const CREATE_OR_UPDATE_ROLE: &str = "SELECT format(\
    CASE WHEN EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1::text) \
         THEN 'ALTER ROLE %1$I WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD %2$L' \
         ELSE 'CREATE ROLE %1$I WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD %2$L' \
    END, $1::text, $2::text)";
const SET_SEARCH_PATH: &str =
    "SELECT format('ALTER ROLE %I SET search_path = %I', $1::text, $2::text)";
const CREATE_SCHEMA: &str =
    "SELECT format('CREATE SCHEMA IF NOT EXISTS %I AUTHORIZATION %I', $1::text, $2::text)";
const OWN_SCHEMA: &str = "SELECT format('ALTER SCHEMA %I OWNER TO %I', $1::text, $2::text)";
const GRANT_CONNECT: &str =
    "SELECT format('GRANT CONNECT ON DATABASE %I TO %I', $1::text, $2::text)";
const REVOKE_DATABASE_FROM_PUBLIC: &str =
    "SELECT format('REVOKE ALL ON DATABASE %I FROM PUBLIC', $1::text)";

/// Creates or updates the five accounts and schemas of `request`. Safe to run again and in
/// parallel. Run it with an administrator connection to `request.database`.
pub async fn provision(
    admin: &mut PgConnection,
    request: &ProvisionRequest<'_>,
) -> Result<(), ProvisionError> {
    if !is_valid_role_prefix(request.role_prefix) {
        return Err(ProvisionError::InvalidRolePrefix);
    }
    let mut transaction = admin.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(PROVISION_LOCK_KEY)
        .execute(&mut *transaction)
        .await?;
    for credential in request.credentials {
        let account = credential.service.account_with_prefix(request.role_prefix);
        let schema = credential.service.schema();
        let statement = server_statement(
            &mut transaction,
            CREATE_OR_UPDATE_ROLE,
            &[&account, &credential.password],
        )
        .await?;
        run(&mut transaction, statement).await?;
        let by_account = [(SET_SEARCH_PATH, [&account[..], schema])];
        let by_schema = [
            (CREATE_SCHEMA, [schema, &account[..]]),
            (OWN_SCHEMA, [schema, &account[..]]),
        ];
        for (template, arguments) in by_account.into_iter().chain(by_schema) {
            let statement = server_statement(&mut transaction, template, &arguments).await?;
            run(&mut transaction, statement).await?;
        }
        let statement = server_statement(
            &mut transaction,
            GRANT_CONNECT,
            &[request.database, &account],
        )
        .await?;
        run(&mut transaction, statement).await?;
    }
    let statement = server_statement(
        &mut transaction,
        REVOKE_DATABASE_FROM_PUBLIC,
        &[request.database],
    )
    .await?;
    run(&mut transaction, statement).await?;
    sqlx::query("REVOKE ALL ON SCHEMA public FROM PUBLIC")
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(())
}

fn is_valid_role_prefix(prefix: &str) -> bool {
    prefix.len() <= MAX_ROLE_PREFIX_LEN
        && prefix
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

async fn server_statement(
    transaction: &mut Transaction<'_, Postgres>,
    template: &'static str,
    arguments: &[&str],
) -> Result<String, sqlx::Error> {
    let mut query = sqlx::query_scalar(template);
    for argument in arguments {
        query = query.bind(*argument);
    }
    query.fetch_one(&mut **transaction).await
}

async fn run(
    transaction: &mut Transaction<'_, Postgres>,
    statement: String,
) -> Result<(), sqlx::Error> {
    // The text was produced by Postgres `format` with `%I` and `%L` from the service enum and the
    // caller's password, never by string concatenation here.
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(&mut **transaction)
        .await?;
    Ok(())
}
