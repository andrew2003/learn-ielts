// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]

use common::db::{ProvisionRequest, Service, ServiceCredential, connect_with, provision};
use sqlx::PgPool;
use test_support::postgres::TestDatabase;

/// A fresh database with the five service accounts provisioned (development passwords).
#[cfg(test)]
pub async fn provisioned_database() -> TestDatabase {
    let database = TestDatabase::create().await.unwrap();
    provision_all(&database).await;
    database
}

#[cfg(test)]
pub async fn provision_all(database: &TestDatabase) {
    let credentials = ServiceCredential::development_for_all();
    let mut admin = database.admin_connection().await.unwrap();
    provision(
        &mut admin,
        &ProvisionRequest {
            database: database.name(),
            role_prefix: database.role_prefix(),
            credentials: &credentials,
        },
    )
    .await
    .unwrap();
}

#[cfg(test)]
pub fn development_password(service: Service) -> String {
    ServiceCredential::development(service).password
}

#[cfg(test)]
pub async fn pool_for(database: &TestDatabase, service: Service) -> PgPool {
    let options = database.options_for(service.account(), &development_password(service));
    connect_with(options, service).await.unwrap()
}

/// The five-character SQLSTATE of a database error, if the error came from the server.
#[cfg(test)]
pub fn sqlstate(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|db_error| db_error.code().map(|code| code.into_owned()))
}
