// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]
#![cfg(test)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, header};
use common::auth::{AccessTokenVerifier, InternalClaims, InternalKey, Role};
use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_service_migrations,
};
use common::events::{Clock, IdGenerator, Outbox, UuidV7Generator};
use identity::app::{AppState, router};
use identity::domain::random::{RandomSource, SystemRandom};
use identity::keys::IdentityKeys;
use identity::mail::MemoryMailer;
use serde_json::{Value, json};
use sqlx::PgPool;
use test_support::postgres::TestDatabase;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

pub const DEVICE_NAME: &str = "Chrome on Linux";

/// A clock that only moves when the test says so.
pub struct ManualClock(Mutex<OffsetDateTime>);

impl ManualClock {
    pub fn new() -> Self {
        let start = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        Self(Mutex::new(start))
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

/// Who the gateway would say is calling.
#[derive(Debug, Clone, Copy)]
pub struct Caller {
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub device_id: Uuid,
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

    pub fn set_cookies(&self) -> Vec<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok().map(str::to_owned))
            .collect()
    }

    /// The value of cookie `name` among the `Set-Cookie` lines.
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.set_cookies().into_iter().find_map(|line| {
            let first = line.split(';').next()?;
            let (key, value) = first.split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
    }

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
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

pub fn patch(path: &str) -> Req {
    Req::new("PATCH", path)
}

pub fn delete(path: &str) -> Req {
    Req::new("DELETE", path)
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

    /// A new key for this call.
    pub fn fresh_key(self) -> Self {
        self.key(Uuid::now_v7())
    }

    pub fn cookie(self, name: &str, value: &str) -> Self {
        self.header("cookie", &format!("{name}={value}"))
    }
}

pub struct Harness {
    pub db: TestDatabase,
    pub pool: PgPool,
    pub state: Arc<AppState>,
    pub clock: Arc<ManualClock>,
    pub mailer: Arc<MemoryMailer>,
    pub internal_key: InternalKey,
    app: Router,
}

impl Harness {
    pub async fn new() -> Self {
        Self::with_random(Arc::new(SystemRandom)).await
    }

    pub async fn with_random(random: Arc<dyn RandomSource>) -> Self {
        let db = TestDatabase::create().await.unwrap();
        let mut admin = db.admin_connection().await.unwrap();
        provision(
            &mut admin,
            &ProvisionRequest {
                database: db.name(),
                role_prefix: db.role_prefix(),
                credentials: &[ServiceCredential::development(Service::Identity)],
            },
        )
        .await
        .unwrap();
        drop(admin);
        let options = db.options_for(
            Service::Identity.account(),
            &ServiceCredential::development(Service::Identity).password,
        );
        let pool = connect_with(options, Service::Identity).await.unwrap();
        run_service_migrations(&pool, &identity::migrator())
            .await
            .unwrap();
        let clock = Arc::new(ManualClock::new());
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidV7Generator);
        let mailer = Arc::new(MemoryMailer::new());
        let internal_key = InternalKey::development();
        let state = Arc::new(AppState {
            pool: pool.clone(),
            clock: clock.clone(),
            ids: ids.clone(),
            random,
            mailer: mailer.clone(),
            keys: IdentityKeys::from_master(&[7u8; 32]).unwrap(),
            internal_key: internal_key.clone(),
            outbox: Outbox::with_sources(Service::Identity, clock.clone(), ids),
        });
        let app = router(state.clone());
        Self {
            db,
            pool,
            state,
            clock,
            mailer,
            internal_key,
            app,
        }
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub fn internal_token(&self, caller: Option<Caller>) -> String {
        let claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.now());
        let claims = match caller {
            Some(caller) => claims.with_user(
                caller.user_id,
                caller.session_id,
                caller.device_id,
                vec![Role::Learner],
                vec![],
            ),
            None => claims,
        };
        self.internal_key.sign(&claims).unwrap()
    }

    /// `X-Internal-Auth` of the gateway for `caller`.
    pub fn as_user(&self, request: Req, caller: Caller) -> Req {
        let token = self.internal_token(Some(caller));
        request.header("X-Internal-Auth", &token)
    }

    pub fn as_service(&self, request: Req) -> Req {
        let token = self.internal_token(None);
        request.header("X-Internal-Auth", &token)
    }

    pub async fn send(&self, request: Req) -> Reply {
        let mut builder = Request::builder().method(request.method).uri(&request.path);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let body = request.body.map_or_else(Body::empty, Body::from);
        let response = self
            .app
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

    pub async fn request_otp(&self, email: &str) -> Reply {
        self.send(
            post("/api/v1/auth/otp")
                .fresh_key()
                .json(&json!({"email": email, "locale": "en"})),
        )
        .await
    }

    pub fn device_json(name: &str) -> Value {
        json!({"name": name, "platform": "web", "app_version": "0.1.0"})
    }

    pub async fn verify(&self, challenge_id: &str, code: &str) -> Reply {
        self.verify_as(challenge_id, code, DEVICE_NAME).await
    }

    pub async fn verify_as(&self, challenge_id: &str, code: &str, device: &str) -> Reply {
        self.send(post("/api/v1/auth/otp/verify").fresh_key().json(&json!({
            "challenge_id": challenge_id,
            "code": code,
            "device": Self::device_json(device),
        })))
        .await
    }

    /// Asks for a code, reads it from the mailbox, signs in. The clock moves on by 61 seconds so
    /// that the next code for the same address is allowed.
    pub async fn sign_in_device(&self, email: &str, device: &str) -> SignedIn {
        let asked = self.request_otp(email).await;
        assert_eq!(asked.status, 202, "{}", asked.text());
        let challenge_id = asked.json()["challenge_id"].as_str().unwrap().to_owned();
        let code = self.mailer.last_code_for(email).unwrap();
        let reply = self.verify_as(&challenge_id, &code, device).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        self.clock.advance(61);
        let body = reply.json();
        SignedIn {
            caller: Caller {
                user_id: parse_uuid(&body["user"]["id"]),
                session_id: parse_uuid(&body["session_id"]),
                device_id: parse_uuid(&body["device_id"]),
            },
            access: reply.cookie("ielts_at").unwrap(),
            refresh: reply.cookie("ielts_rt").unwrap(),
            body,
        }
    }

    pub async fn sign_in(&self, email: &str) -> SignedIn {
        self.sign_in_device(email, DEVICE_NAME).await
    }

    pub async fn refresh_with(&self, token: &str) -> Reply {
        self.send(post("/api/v1/auth/refresh").cookie("ielts_rt", token))
            .await
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    pub async fn event_subjects(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT subject FROM outbox_events ORDER BY created_at, event_id")
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    pub async fn events_named(&self, subject: &'static str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT payload FROM outbox_events WHERE subject = $1 ORDER BY created_at, event_id",
        )
        .bind(subject)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// A device with a live session, written straight into the tables.
    pub async fn seed_device(
        &self,
        user_id: Uuid,
        name: &str,
        last_used_at: OffsetDateTime,
    ) -> Caller {
        let device_id = Uuid::now_v7();
        let session_id = Uuid::now_v7();
        let hash = Uuid::now_v7().as_bytes().to_vec();
        sqlx::query(
            "INSERT INTO devices (id, user_id, name, platform, app_version, created_at, last_used_at) \
             VALUES ($1, $2, $3, 'web', '0.1.0', $4, $4)",
        )
        .bind(device_id)
        .bind(user_id)
        .bind(name)
        .bind(last_used_at)
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sessions (id, user_id, device_id, created_at, last_refreshed_at, expires_at, current_token_hash) \
             VALUES ($1, $2, $3, $4, $4, $5, $6)",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(device_id)
        .bind(last_used_at)
        .bind(self.now() + Duration::days(30))
        .bind(&hash)
        .execute(&self.pool)
        .await
        .unwrap();
        Caller {
            user_id,
            session_id,
            device_id,
        }
    }

    pub fn verifier(&self) -> AccessTokenVerifier {
        AccessTokenVerifier::from_jwks(&self.state.keys.signer().jwks())
    }
}

pub struct SignedIn {
    pub caller: Caller,
    pub access: String,
    pub refresh: String,
    pub body: Value,
}

pub fn parse_uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

/// Random source that hands out the same code every time (it fills with zero bytes).
pub struct ZeroRandom;

impl RandomSource for ZeroRandom {
    fn fill(&self, buffer: &mut [u8]) -> bool {
        buffer.fill(0);
        true
    }
}

/// A database with the `identity` account and schema made, but no tables yet.
pub async fn provisioned_database() -> TestDatabase {
    let db = TestDatabase::create().await.unwrap();
    let mut admin = db.admin_connection().await.unwrap();
    provision(
        &mut admin,
        &ProvisionRequest {
            database: db.name(),
            role_prefix: db.role_prefix(),
            credentials: &[ServiceCredential::development(Service::Identity)],
        },
    )
    .await
    .unwrap();
    db
}

pub fn database_url(db: &TestDatabase) -> String {
    db.url_for(
        Service::Identity.account(),
        &ServiceCredential::development(Service::Identity).password,
    )
}

pub async fn identity_pool(db: &TestDatabase) -> PgPool {
    let options = db.options_for(
        Service::Identity.account(),
        &ServiceCredential::development(Service::Identity).password,
    );
    connect_with(options, Service::Identity).await.unwrap()
}
