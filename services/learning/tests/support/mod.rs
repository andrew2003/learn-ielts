// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]
#![cfg(test)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request};
use common::auth::{InternalClaims, InternalKey, Role};
use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_service_migrations,
};
use common::events::{
    Clock, Delivery, EventContext, IdGenerator, Outbox, SystemClock, UuidV7Generator,
};
use learning::ai_media::fake::FakeAiMedia;
use learning::app::{AppState, router};
use learning::content::fake::FakeContent;
use learning::events::graded::GradedHandler;
use learning::lock::ExamLock;
use learning::practice::fake::FakePractice;
use serde_json::{Value, json};
use sqlx::PgPool;
use test_support::postgres::TestDatabase;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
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

/// A clock that only moves when the test says so.
pub struct ManualClock(Mutex<OffsetDateTime>);

impl ManualClock {
    pub fn new() -> Self {
        Self(Mutex::new(OffsetDateTime::now_utc()))
    }

    pub fn advance(&self, seconds: i64) {
        let mut now = self.0.lock().unwrap();
        *now += Duration::seconds(seconds);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> OffsetDateTime {
        *self.0.lock().unwrap()
    }
}

pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }
}

/// The router on a real database with scripted `practice` and `content`.
pub struct Api {
    pub db: Db,
    pub clock: Arc<ManualClock>,
    pub practice: Arc<FakePractice>,
    pub content: Arc<FakeContent>,
    pub ai_media: Arc<FakeAiMedia>,
    pub lock: Arc<ExamLock>,
    pub internal_key: InternalKey,
    router: Router,
}

impl Api {
    pub async fn new() -> Self {
        Self::build(false).await
    }

    /// The same, but `AI_MEDIA_URL` is not set: the port answers unavailable to every call.
    pub async fn without_ai_media() -> Self {
        Self::build(true).await
    }

    async fn build(unconfigured: bool) -> Self {
        let db = Db::new().await;
        let clock = Arc::new(ManualClock::new());
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidV7Generator);
        let practice = Arc::new(FakePractice::new());
        let content = Arc::new(FakeContent::new());
        let ai_media = Arc::new(FakeAiMedia::new());
        let lock = Arc::new(ExamLock::new(clock.clone(), practice.clone()));
        let internal_key = InternalKey::development();
        let state = Arc::new(AppState {
            pool: db.pool.clone(),
            clock: clock.clone(),
            ids: ids.clone(),
            internal_key: internal_key.clone(),
            outbox: Outbox::with_sources(Service::Learning, clock.clone(), ids),
            practice: practice.clone(),
            content: content.clone(),
            lock: lock.clone(),
            ai_media: if unconfigured {
                Arc::new(learning::ai_media::Unconfigured)
            } else {
                ai_media.clone()
            },
            translate_wait: std::time::Duration::from_secs(1),
        });
        Self {
            db,
            clock,
            practice,
            content,
            ai_media,
            lock,
            internal_key,
            router: router(state),
        }
    }

    /// `GET path` as the signed-in `user_id`, with the headers of the gateway.
    pub async fn get_as(&self, user_id: Uuid, path: &str) -> Reply {
        let claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.clock.now())
                .with_user(
                    user_id,
                    Uuid::now_v7(),
                    Uuid::now_v7(),
                    vec![Role::Learner],
                    vec![],
                );
        let token = self.internal_key.sign(&claims).unwrap();
        self.send(
            Request::get(path)
                .header("X-Internal-Auth", token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    /// `POST path` with a JSON body as the signed-in `user_id`; `key` is the `Idempotency-Key`.
    pub async fn post_as(
        &self,
        user_id: Uuid,
        path: &str,
        body: &Value,
        key: Option<&str>,
    ) -> Reply {
        let claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.clock.now())
                .with_user(
                    user_id,
                    Uuid::now_v7(),
                    Uuid::now_v7(),
                    vec![Role::Learner],
                    vec![],
                );
        let token = self.internal_key.sign(&claims).unwrap();
        let mut request = Request::post(path)
            .header("X-Internal-Auth", token)
            .header("Content-Type", "application/json");
        if let Some(key) = key {
            request = request.header("Idempotency-Key", key);
        }
        self.send(request.body(Body::from(body.to_string())).unwrap())
            .await
    }

    pub async fn send(&self, request: Request<Body>) -> Reply {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.unwrap().to_vec();
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            bytes,
        }
    }
}

impl Api {
    /// The time of the manual clock.
    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }
}
