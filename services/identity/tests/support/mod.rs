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

const WAITING_FOR_A_LOCK: &str = "SELECT count(*) FROM pg_stat_activity \
    WHERE datname = current_database() AND wait_event_type = 'Lock'";
const LOCK_WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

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

    /// `X-Internal-Auth` of the gateway for a caller with `roles`; `confirmed` says the person
    /// sent a valid step-up proof.
    pub fn as_roles(&self, request: Req, caller: Caller, roles: &[Role], confirmed: bool) -> Req {
        let mut claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.now())
                .with_user(
                    caller.user_id,
                    caller.session_id,
                    caller.device_id,
                    roles.to_vec(),
                    vec![],
                );
        if confirmed {
            claims = claims.with_step_up();
        }
        let token = self.internal_key.sign(&claims).unwrap();
        request.header("X-Internal-Auth", &token)
    }

    pub fn as_admin(&self, request: Req, caller: Caller) -> Req {
        self.as_roles(request, caller, &[Role::Admin], false)
    }

    /// An admin who has just confirmed again.
    pub fn as_confirmed_admin(&self, request: Req, caller: Caller) -> Req {
        self.as_roles(request, caller, &[Role::Admin], true)
    }

    /// A staff account written straight into the tables.
    pub async fn make_staff(&self, email: &str, role: &str) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO users (id, account_type, email, created_at, updated_at) \
             VALUES ($1, 'staff', $2, $3, $3)",
        )
        .bind(id)
        .bind(email)
        .bind(self.now())
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO user_roles (user_id, account_type, role, created_at) \
             VALUES ($1, 'staff', $2, $3)",
        )
        .bind(id)
        .bind(role)
        .bind(self.now())
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    pub async fn request_staff_otp(&self, email: &str) -> Reply {
        self.send(
            post("/api/v1/auth/otp")
                .fresh_key()
                .json(&json!({"email": email, "locale": "en", "account": "staff"})),
        )
        .await
    }

    /// Asks for a staff code and signs in with it. The clock moves on by 61 seconds.
    pub async fn sign_in_staff(&self, email: &str) -> SignedIn {
        let asked = self.request_staff_otp(email).await;
        assert_eq!(asked.status, 202, "{}", asked.text());
        let challenge_id = asked.json()["challenge_id"].as_str().unwrap().to_owned();
        let code = self.mailer.last_code_for(email).unwrap();
        let reply = self.verify(&challenge_id, &code).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        self.clock.advance(61);
        signed_in(&reply)
    }

    /// A staff account of `role`, made and signed in.
    pub async fn staff(&self, email: &str, role: &str) -> SignedIn {
        self.make_staff(email, role).await;
        self.sign_in_staff(email).await
    }

    /// Turns two-step sign-in on for the caller of `signed`.
    pub async fn enable_two_factor(&self, signed: &SignedIn) -> TwoFactor {
        let setup = self
            .send(self.as_staff(post("/api/v1/auth/2fa/setup").fresh_key(), signed))
            .await;
        assert_eq!(setup.status, 200, "{}", setup.text());
        let secret = secret_of(setup.json()["otpauth_url"].as_str().unwrap());
        let code = totp(&secret, self.now());
        let verified = self
            .send(
                self.as_staff(
                    post("/api/v1/auth/2fa/verify")
                        .fresh_key()
                        .json(&json!({"code": code})),
                    signed,
                ),
            )
            .await;
        assert_eq!(verified.status, 200, "{}", verified.text());
        let recovery_codes = verified.json()["recovery_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|code| code.as_str().unwrap().to_owned())
            .collect();
        // The next code belongs to a later time step, so it is not a repeat.
        self.clock.advance(60);
        TwoFactor {
            secret,
            recovery_codes,
        }
    }

    /// The request of a signed-in staff member, with the roles of their session.
    pub fn as_staff(&self, request: Req, signed: &SignedIn) -> Req {
        let roles: Vec<Role> = signed.body["user"]["roles"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|role| Role::parse(role.as_str().unwrap()))
            .collect();
        self.as_roles(request, signed.caller, &roles, false)
    }

    /// `(action, actor_id, actor_role, target_id)` of every audit row, oldest first.
    pub async fn audit_rows(&self) -> Vec<(String, Option<Uuid>, String, String)> {
        sqlx::query_as(
            "SELECT action, actor_id, actor_role, target_id FROM audit_log ORDER BY at, id",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    pub async fn audit_actions(&self) -> Vec<String> {
        self.audit_rows()
            .await
            .into_iter()
            .map(|(action, ..)| action)
            .collect()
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
        signed_in(&reply)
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

    /// Waits until `expected` statements of this database wait for a lock, or `done` says that
    /// there is nothing left to wait for.
    pub async fn until_waiting(&self, expected: i64, done: impl Fn() -> bool) {
        let waiting = async {
            while !done() && self.count(WAITING_FOR_A_LOCK).await < expected {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(LOCK_WAIT_LIMIT, waiting)
            .await
            .unwrap();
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

fn signed_in(reply: &Reply) -> SignedIn {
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

/// What the person keeps after turning two-step sign-in on.
pub struct TwoFactor {
    pub secret: Vec<u8>,
    pub recovery_codes: Vec<String>,
}

/// The `secret` of an `otpauth://` URL, decoded from base32.
pub fn secret_of(url: &str) -> Vec<u8> {
    let encoded = url
        .split_once("secret=")
        .and_then(|(_, rest)| rest.split('&').next())
        .unwrap();
    let mut bytes = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for symbol in encoded.bytes() {
        let value = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
            .iter()
            .position(|candidate| *candidate == symbol)
            .unwrap();
        buffer = (buffer << 5) | u32::try_from(value).unwrap();
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    bytes
}

/// The code an authenticator app shows at `at`, computed apart from the service.
pub fn totp(secret: &[u8], at: OffsetDateTime) -> String {
    use hmac::{Hmac, KeyInit, Mac};

    let counter = u64::try_from(at.unix_timestamp() / 30).unwrap();
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(secret).unwrap();
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[19] & 0x0f);
    let word = u32::from_be_bytes(digest[offset..offset + 4].try_into().unwrap()) & 0x7fff_ffff;
    format!("{:06}", word % 1_000_000)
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
