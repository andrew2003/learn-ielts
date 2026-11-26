//! A throw-away database per test. Enabled by the `postgres` feature; product crates never use it.
//!
//! Role names are cluster-wide, so every test database also gets its own role prefix. Tests that
//! provision service accounts therefore never touch each other's accounts or passwords.

use std::fmt;
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

use crate::env::{MissingEnv, TEST_DATABASE_URL_VAR, test_database_url};

const ROLE_PREFIX_HEX_LEN: usize = 12;

pub enum TestDbError {
    Env(MissingEnv),
    Url(sqlx::Error),
    Database(sqlx::Error),
}

impl fmt::Debug for TestDbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Env(error) => fmt::Debug::fmt(error, f),
            Self::Url(error) => f.debug_tuple("Url").field(error).finish(),
            Self::Database(error) => f.debug_tuple("Database").field(error).finish(),
        }
    }
}

impl fmt::Display for TestDbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Env(error) => error.fmt(f),
            Self::Url(error) => write!(f, "{TEST_DATABASE_URL_VAR} is not a valid URL: {error}"),
            Self::Database(error) => write!(f, "test database error: {error}"),
        }
    }
}

impl std::error::Error for TestDbError {}

impl From<MissingEnv> for TestDbError {
    fn from(error: MissingEnv) -> Self {
        Self::Env(error)
    }
}

/// Owns a database called `t_<uuid>`. It is removed (with `FORCE`) together with the roles
/// of its prefix when the value goes out of scope, also when the test panics.
#[derive(Debug)]
pub struct TestDatabase {
    cluster: PgConnectOptions,
    cluster_password_encoded: Option<String>,
    name: String,
    role_prefix: String,
    extra_databases: Vec<String>,
}

impl TestDatabase {
    pub async fn create() -> Result<Self, TestDbError> {
        let url = test_database_url()?;
        let cluster = PgConnectOptions::from_str(&url).map_err(TestDbError::Url)?;
        let id = Uuid::now_v7().simple().to_string();
        let name = format!("t_{id}");
        let random_part = &id[id.len() - ROLE_PREFIX_HEX_LEN..];
        let role_prefix = format!("r{random_part}_");
        let mut connection = PgConnection::connect_with(&cluster)
            .await
            .map_err(TestDbError::Database)?;
        create_database(&mut connection, &name).await?;
        Ok(Self {
            cluster,
            cluster_password_encoded: password_of(&url),
            name,
            role_prefix,
            extra_databases: Vec::new(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Prefix for account names made in this database (`<prefix><account>`).
    pub fn role_prefix(&self) -> &str {
        &self.role_prefix
    }

    /// The test cluster's administrator, connected to this database.
    pub fn admin_options(&self) -> PgConnectOptions {
        self.cluster.clone().database(&self.name)
    }

    pub async fn admin_connection(&self) -> Result<PgConnection, TestDbError> {
        PgConnection::connect_with(&self.admin_options())
            .await
            .map_err(TestDbError::Database)
    }

    pub fn admin_url(&self) -> String {
        let user = percent_encode(self.cluster.get_username());
        let credentials = match &self.cluster_password_encoded {
            Some(password) => format!("{user}:{password}"),
            None => user,
        };
        self.url_with(&credentials, &self.name)
    }

    /// Options of `<role_prefix><account>` with `password`, for this database.
    pub fn options_for(&self, account: &str, password: &str) -> PgConnectOptions {
        self.options_for_database(account, password, &self.name)
    }

    pub fn options_for_database(
        &self,
        account: &str,
        password: &str,
        database: &str,
    ) -> PgConnectOptions {
        self.cluster
            .clone()
            .username(&format!("{}{account}", self.role_prefix))
            .password(password)
            .database(database)
    }

    /// Same as [`Self::options_for`] as a URL, with every special character percent-encoded.
    pub fn url_for(&self, account: &str, password: &str) -> String {
        let user = format!("{}{account}", self.role_prefix);
        let credentials = format!("{}:{}", percent_encode(&user), percent_encode(password));
        self.url_with(&credentials, &self.name)
    }

    fn url_with(&self, credentials: &str, database: &str) -> String {
        format!(
            "postgres://{credentials}@{host}:{port}/{database}",
            host = self.cluster.get_host(),
            port = self.cluster.get_port(),
            database = percent_encode(database),
        )
    }

    /// A second, empty database that is removed together with this one.
    pub async fn create_extra_database(&mut self) -> Result<String, TestDbError> {
        let name = format!("t_{}", Uuid::now_v7().simple());
        let mut connection = PgConnection::connect_with(&self.cluster)
            .await
            .map_err(TestDbError::Database)?;
        create_database(&mut connection, &name).await?;
        self.extra_databases.push(name.clone());
        Ok(name)
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        let cluster = self.cluster.clone();
        let databases: Vec<String> = std::iter::once(self.name.clone())
            .chain(self.extra_databases.drain(..))
            .collect();
        let role_prefix = self.role_prefix.clone();
        let cleanup = std::thread::spawn(move || cleanup(cluster, &databases, &role_prefix));
        match cleanup.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("test database cleanup failed: {error}"),
            Err(_) => eprintln!("test database cleanup thread panicked"),
        }
    }
}

fn cleanup(
    cluster: PgConnectOptions,
    databases: &[String],
    role_prefix: &str,
) -> Result<(), sqlx::Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(sqlx::Error::Io)?;
    runtime.block_on(async {
        let mut connection = PgConnection::connect_with(&cluster).await?;
        for database in databases {
            let statement: String = sqlx::query_scalar(
                "SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', $1::text)",
            )
            .bind(database)
            .fetch_one(&mut connection)
            .await?;
            sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(&mut connection)
                .await?;
        }
        let statements: Vec<String> = sqlx::query_scalar(
            "SELECT format('DROP ROLE IF EXISTS %I', rolname) FROM pg_roles \
             WHERE left(rolname, length($1::text)) = $1::text",
        )
        .bind(role_prefix)
        .fetch_all(&mut connection)
        .await?;
        for statement in statements {
            sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(&mut connection)
                .await?;
        }
        Ok(())
    })
}

async fn create_database(connection: &mut PgConnection, name: &str) -> Result<(), TestDbError> {
    let statement: String = sqlx::query_scalar("SELECT format('CREATE DATABASE %I', $1::text)")
        .bind(name)
        .fetch_one(&mut *connection)
        .await
        .map_err(TestDbError::Database)?;
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(connection)
        .await
        .map_err(TestDbError::Database)?;
    Ok(())
}

/// Everything except RFC 3986 unreserved characters becomes `%XX`.
pub fn percent_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The password as written in the URL (still percent-encoded).
fn password_of(url: &str) -> Option<String> {
    let authority = url.split_once("://")?.1.split('/').next()?;
    let userinfo = authority.rsplit_once('@')?.0;
    Some(userinfo.split_once(':')?.1.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encode_keeps_unreserved_and_escapes_the_rest() {
        assert_eq!(percent_encode("abc-1_2.3~"), "abc-1_2.3~");
        assert_eq!(percent_encode("x'; --"), "x%27%3B%20--");
        assert_eq!(percent_encode("@:/"), "%40%3A%2F");
    }

    #[test]
    fn t1_08_test_database_error_debug_tells_how_to_start_a_slot() {
        let error = TestDbError::from(MissingEnv {
            name: TEST_DATABASE_URL_VAR,
        });
        let debug = format!("{error:?}");
        assert!(debug.contains("slot.py up"), "{debug}");
    }

    #[test]
    fn password_of_reads_the_password_part() {
        assert_eq!(
            password_of("postgres://u:p%40ss@127.0.0.1:1/db").as_deref(),
            Some("p%40ss")
        );
        assert_eq!(password_of("postgres://u@127.0.0.1:1/db"), None);
    }
}
