// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]
#![cfg(test)]

pub mod admin;
pub mod files;
pub mod grammar;
pub mod listening;
pub mod pdf;

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use ai_media::adapters::object_store::MemoryStore;
use ai_media::adapters::{AdapterSet, ProviderStatus, provider_statuses};
use ai_media::app::{AppState, router};
use ai_media::domain::codes::JobError;
use ai_media::domain::output::{JobMeta, JobOutput};
use ai_media::domain::profile::{Profile, Profiles};
use ai_media::worker::{JobContext, JobHandler, Registry, Worker, WorkerSettings};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request};
use common::auth::{InternalClaims, InternalKey, Role};
use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_service_migrations,
};
use common::events::{Clock, IdGenerator, Outbox, UuidV7Generator};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use sqlx::PgPool;
use test_support::postgres::TestDatabase;
use time::{Duration, OffsetDateTime};
use tokio::sync::Notify;
use tower::ServiceExt;
use uuid::Uuid;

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
                credentials: &[ServiceCredential::development(Service::AiMedia)],
            },
        )
        .await
        .unwrap();
        drop(admin);
        let options = db.options_for(
            Service::AiMedia.account(),
            &ServiceCredential::development(Service::AiMedia).password,
        );
        let pool = connect_with(options, Service::AiMedia).await.unwrap();
        run_service_migrations(&pool, &ai_media::migrator())
            .await
            .unwrap();
        Self { db, pool }
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}

/// A clock that only moves when the test says so.
pub struct ManualClock(Mutex<OffsetDateTime>);

impl ManualClock {
    pub fn new() -> Self {
        Self(Mutex::new(OffsetDateTime::now_utc()))
    }

    pub fn advance(&self, seconds: i64) {
        *self.0.lock().unwrap() += Duration::seconds(seconds);
    }

    pub fn set(&self, at: OffsetDateTime) {
        *self.0.lock().unwrap() = at;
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

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }

    /// The error body without the trace id, to compare two refusals.
    pub fn without_trace(&self) -> Value {
        let mut body = self.json();
        if let Some(map) = body.as_object_mut() {
            map.remove("trace_id");
        }
        body
    }
}

pub struct Req {
    method: &'static str,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

pub fn get(path: &str) -> Req {
    Req::new("GET", path)
}

pub fn post(path: &str) -> Req {
    Req::new("POST", path)
}

pub fn put(path: &str) -> Req {
    Req::new("PUT", path)
}

impl Req {
    fn new(method: &'static str, path: &str) -> Self {
        Self {
            method,
            path: path.to_owned(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn json(mut self, body: &Value) -> Self {
        self.body = Some(body.to_string());
        self.header("content-type", "application/json")
    }

    pub fn raw(mut self, body: &str) -> Self {
        self.body = Some(body.to_owned());
        self.header("content-type", "application/json")
    }

    pub fn key(self, key: Uuid) -> Self {
        self.header("Idempotency-Key", &key.to_string())
    }

    pub fn fresh_key(self) -> Self {
        self.key(Uuid::now_v7())
    }
}

/// Who the gateway would say is calling.
#[derive(Debug, Clone, Copy)]
pub struct Caller {
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub device_id: Uuid,
}

impl Caller {
    pub fn new() -> Self {
        Self {
            user_id: Uuid::now_v7(),
            session_id: Uuid::now_v7(),
            device_id: Uuid::now_v7(),
        }
    }
}

pub struct Api {
    pub db: Db,
    pub state: Arc<AppState>,
    pub clock: Arc<ManualClock>,
    pub internal_key: InternalKey,
    pub wake: Arc<Notify>,
    router: Router,
}

impl Api {
    pub async fn new() -> Self {
        Self::with_profiles(Profiles::built_in()).await
    }

    pub async fn with_profiles(profiles: Profiles) -> Self {
        Self::with_setup(profiles, provider_statuses(&AdapterSet::fake(), None)).await
    }

    pub async fn with_setup(profiles: Profiles, providers: Vec<ProviderStatus>) -> Self {
        let db = Db::new().await;
        let clock = Arc::new(ManualClock::new());
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidV7Generator);
        let internal_key = InternalKey::development();
        let wake = Arc::new(Notify::new());
        let state = Arc::new(AppState {
            pool: db.pool.clone(),
            clock: clock.clone(),
            ids: ids.clone(),
            internal_key: internal_key.clone(),
            outbox: Arc::new(Outbox::with_sources(Service::AiMedia, clock.clone(), ids)),
            store: Some(Arc::new(MemoryStore::new())),
            wake: wake.clone(),
            providers,
        });
        let router = router(state.clone());
        ai_media::store::profiles::seed_missing(&db.pool, &profiles, clock.now())
            .await
            .unwrap();
        Self {
            db,
            state,
            clock,
            internal_key,
            wake,
            router,
        }
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    /// Stores `profile` as a version of its task and makes it the active one.
    pub async fn activate(&self, profile: Profile) {
        let version = i32::try_from(profile.version).unwrap();
        sqlx::query(
            "INSERT INTO ai_profiles (task, version, provider, model, params, prompt_version, \
             mode, limits, fallback, created_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'test')",
        )
        .bind(&profile.task)
        .bind(version)
        .bind(&profile.provider)
        .bind(&profile.model)
        .bind(Value::Object(profile.params.clone()))
        .bind(i32::try_from(profile.prompt_version).unwrap())
        .bind(&profile.mode)
        .bind(Value::Object(profile.limits.clone()))
        .bind(&profile.fallback)
        .bind(self.now())
        .execute(&self.db.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO ai_profile_active (task, version) VALUES ($1, $2) \
             ON CONFLICT (task) DO UPDATE SET version = EXCLUDED.version",
        )
        .bind(&profile.task)
        .bind(version)
        .execute(&self.db.pool)
        .await
        .unwrap();
    }

    pub fn as_user(&self, request: Req, caller: Caller) -> Req {
        let claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.now())
                .with_user(
                    caller.user_id,
                    caller.session_id,
                    caller.device_id,
                    vec![Role::Learner],
                    vec![],
                );
        request.header("X-Internal-Auth", &self.internal_key.sign(&claims).unwrap())
    }

    pub fn as_service(&self, request: Req, issuer: &str) -> Req {
        let claims = InternalClaims::for_service(issuer, &Uuid::now_v7().to_string(), self.now());
        request.header("X-Internal-Auth", &self.internal_key.sign(&claims).unwrap())
    }

    pub async fn send(&self, request: Req) -> Reply {
        let mut builder = Request::builder().method(request.method).uri(&request.path);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let body = request.body.map_or_else(Body::empty, Body::from);
        let response = self
            .router
            .clone()
            .oneshot(builder.body(body).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.unwrap().to_vec();
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            bytes,
        }
    }

    /// `createJob` as `service` with a new key.
    pub async fn create(&self, service: &str, body: &Value) -> Reply {
        self.send(self.as_service(post("/internal/v1/jobs").fresh_key().json(body), service))
            .await
    }

    pub async fn create_with_key(&self, service: &str, key: Uuid, body: &Value) -> Reply {
        self.send(self.as_service(post("/internal/v1/jobs").key(key).json(body), service))
            .await
    }

    pub async fn create_ok(&self, kind: &str, user: Option<Uuid>) -> Uuid {
        let reply = self.create("content", &job_body(kind, user)).await;
        assert_eq!(reply.status, 202, "{}", reply.text());
        Uuid::parse_str(reply.json()["job_id"].as_str().unwrap()).unwrap()
    }

    /// `createJob` as `content` with this body; the job must be accepted.
    pub async fn create_ok_with(&self, body: &Value) -> Uuid {
        let reply = self.create("content", body).await;
        assert_eq!(reply.status, 202, "{}", reply.text());
        Uuid::parse_str(reply.json()["job_id"].as_str().unwrap()).unwrap()
    }

    pub async fn get_job(&self, caller: Caller, id: Uuid) -> Reply {
        self.send(self.as_user(get(&format!("/api/v1/jobs/{id}")), caller))
            .await
    }

    pub async fn cancel(&self, caller: Caller, id: Uuid) -> Reply {
        self.send(self.as_user(
            post(&format!("/api/v1/jobs/{id}/cancel")).fresh_key(),
            caller,
        ))
        .await
    }

    pub async fn result(&self, service: &str, id: Uuid) -> Reply {
        self.send(self.as_service(get(&format!("/internal/v1/jobs/{id}/result")), service))
            .await
    }

    pub async fn state_of(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT state FROM jobs WHERE id = $1")
            .bind(id)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    pub async fn column_i32(&self, id: Uuid, column: &'static str) -> i32 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {column} FROM jobs WHERE id = $1"
        )))
        .bind(id)
        .fetch_one(&self.db.pool)
        .await
        .unwrap()
    }

    pub async fn code_of(&self, id: Uuid) -> Option<String> {
        sqlx::query_scalar("SELECT code FROM jobs WHERE id = $1")
            .bind(id)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    pub async fn retryable_of(&self, id: Uuid) -> Option<bool> {
        sqlx::query_scalar("SELECT retryable FROM jobs WHERE id = $1")
            .bind(id)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    /// Payloads of the events with this name, oldest first.
    pub async fn events(&self, subject: &str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT payload FROM outbox_events WHERE subject = $1 ORDER BY created_at, event_id",
        )
        .bind(subject)
        .fetch_all(&self.db.pool)
        .await
        .unwrap()
    }

    pub fn settings(&self) -> Arc<WorkerSettings> {
        Arc::new(WorkerSettings {
            lease: StdDuration::from_secs(600),
            retry_delays: vec![StdDuration::ZERO, StdDuration::ZERO],
            poll: StdDuration::from_millis(20),
        })
    }

    pub fn worker(&self, registry: Registry) -> Worker {
        self.worker_with(registry, self.settings())
    }

    pub fn worker_with(&self, registry: Registry, settings: Arc<WorkerSettings>) -> Worker {
        Worker::new(
            self.db.pool.clone(),
            self.clock.clone(),
            self.state.outbox.clone(),
            Arc::new(registry),
            settings,
            self.wake.clone(),
        )
    }

    /// Runs jobs on `worker` until none is left to run now.
    pub async fn drain(&self, worker: &Worker) -> usize {
        let mut ran = 0;
        while worker.run_once().await.unwrap() {
            ran += 1;
        }
        ran
    }
}

/// A UTC moment that is `hour:minute:second` of 16 January 2027 in Ho Chi Minh City (UTC+7,
/// no summer time), the zone of the default night window.
pub fn saigon(hour: u8, minute: u8, second: u8) -> OffsetDateTime {
    let midnight = OffsetDateTime::from_unix_timestamp(1_800_032_400).unwrap();
    midnight
        + Duration::hours(i64::from(hour))
        + Duration::minutes(i64::from(minute))
        + Duration::seconds(i64::from(second))
}

pub fn job_body(kind: &str, user: Option<Uuid>) -> Value {
    let mut body = json!({
        "kind": kind,
        "priority": "now",
        "resource": {"type": "import", "id": Uuid::now_v7()},
        "input": {"pages": [1, 2]},
    });
    if let Some(user) = user {
        body["user_id"] = json!(user);
    }
    body
}

pub fn output(kind: &str) -> JobOutput {
    JobOutput {
        schema: "test@1".to_owned(),
        meta: JobMeta::new("fake", "fake-model", Some(1), "fake", 1),
        output: Some(json!({"kind": kind})),
        warnings: Vec::new(),
    }
}

type Run = dyn Fn(JobContext) -> BoxFuture<'static, Result<JobOutput, JobError>> + Send + Sync;

/// A handler written as a closure.
pub struct FnHandler(Box<Run>);

impl FnHandler {
    pub fn of<F, Fut>(run: F) -> Arc<dyn JobHandler>
    where
        F: Fn(JobContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<JobOutput, JobError>> + Send + 'static,
    {
        Arc::new(Self(Box::new(move |context| Box::pin(run(context)))))
    }
}

impl JobHandler for FnHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        (self.0)(context.clone())
    }
}

/// Counts the runs of a handler.
#[derive(Clone, Default)]
pub struct Counter(Arc<Mutex<u32>>);

impl Counter {
    pub fn hit(&self) -> u32 {
        let mut count = self.0.lock().unwrap();
        *count += 1;
        *count
    }

    pub fn get(&self) -> u32 {
        *self.0.lock().unwrap()
    }
}

/// A registry with one handler for the kind.
pub fn registry_of(kind: &str, handler: Arc<dyn JobHandler>) -> Registry {
    Registry::new().with(kind, handler)
}
