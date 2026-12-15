// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]
#![cfg(test)]

use std::sync::Arc;

use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_service_migrations,
};
use common::events::{Delivery, EventContext, SystemClock, UuidV7Generator};
use learning::events::graded::GradedHandler;
use serde_json::{Value, json};
use sqlx::PgPool;
use test_support::postgres::TestDatabase;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// A database with the `learning` account and all migrations of this service applied.
pub struct Db {
    pub db: TestDatabase,
    pub pool: PgPool,
}

impl Db {
    pub async fn new() -> Self {
        let db = TestDatabase::create().await.unwrap();
        let mut admin = db.admin_connection().await.unwrap();
        provision(
            &mut admin,
            &ProvisionRequest {
                database: db.name(),
                role_prefix: db.role_prefix(),
                credentials: &[ServiceCredential::development(Service::Learning)],
            },
        )
        .await
        .unwrap();
        drop(admin);
        let options = db.options_for(
            Service::Learning.account(),
            &ServiceCredential::development(Service::Learning).password,
        );
        let pool = connect_with(options, Service::Learning).await.unwrap();
        run_service_migrations(&pool, &learning::migrator())
            .await
            .unwrap();
        Self { db, pool }
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}

pub fn handler() -> GradedHandler {
    GradedHandler::new("practice", Arc::new(SystemClock))
}

pub fn context() -> EventContext {
    EventContext {
        clock: Arc::new(SystemClock),
        ids: Arc::new(UuidV7Generator),
    }
}

/// The payload practice sends for a graded attempt.
pub fn graded_payload(user_id: Uuid, attempt_id: Uuid, grade_version: i32) -> Value {
    json!({
        "attempt_id": attempt_id,
        "user_id": user_id,
        "section_ids": [Uuid::now_v7()],
        "grade_version": grade_version,
        "skill": "listening",
        "mode": "exam",
        "raw": 31,
        "band": 7.0,
        "flags": ["INTERRUPTED"],
        "wrong_question_ids": [Uuid::now_v7(), Uuid::now_v7()],
    })
}

/// Headers of an event as the relay writes them.
pub fn event_headers(event_id: Uuid, user_id: Option<Uuid>) -> Vec<(String, String)> {
    let at = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let mut headers = vec![
        ("event-id".to_owned(), event_id.to_string()),
        ("occurred-at".to_owned(), at),
        ("schema-version".to_owned(), "1".to_owned()),
        ("trace-id".to_owned(), "trace-1".to_owned()),
    ];
    if let Some(user_id) = user_id {
        headers.push(("user-id".to_owned(), user_id.to_string()));
    }
    headers
}

pub fn delivery(subject: &str, event_id: Uuid, user_id: Option<Uuid>, payload: &Value) -> Delivery {
    Delivery {
        subject: subject.to_owned(),
        headers: event_headers(event_id, user_id),
        payload: payload.to_string().into_bytes(),
        delivery_count: 1,
    }
}
