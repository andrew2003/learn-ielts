// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]
#![cfg(test)]

use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request};
use common::auth::{InternalClaims, InternalKey, Role};
use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_service_migrations,
};
use common::events::{Clock, IdGenerator, Outbox, SystemClock, UuidV7Generator};
use content::app::{AppState, router};
use content::store::Ctx;
use content::store::objects::{MemoryStore, ObjectStore, S3Settings, S3Store};
use serde_json::Value;
use sqlx::PgPool;
use test_support::postgres::TestDatabase;
use time::{Duration, OffsetDateTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tower::ServiceExt;
use uuid::Uuid;

pub mod flow;

pub const MIB: usize = 1_048_576;

/// A database with the `content` account and all migrations of this service applied.
pub struct Db {
    pub db: TestDatabase,
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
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
                credentials: &[ServiceCredential::development(Service::Content)],
            },
        )
        .await
        .unwrap();
        drop(admin);
        let options = db.options_for(
            Service::Content.account(),
            &ServiceCredential::development(Service::Content).password,
        );
        let pool = connect_with(options, Service::Content).await.unwrap();
        run_service_migrations(&pool, &content::migrator())
            .await
            .unwrap();
        Self {
            db,
            pool,
            clock: Arc::new(SystemClock),
            ids: Arc::new(UuidV7Generator),
        }
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub fn ctx(&self) -> Ctx<'_> {
        Ctx {
            now: self.now(),
            ids: self.ids.as_ref(),
        }
    }

    pub fn url(&self) -> String {
        self.db.url_for(
            Service::Content.account(),
            &ServiceCredential::development(Service::Content).password,
        )
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    /// A complete file of `owner` with the given declared hash, written straight into the table.
    pub async fn insert_file(
        &self,
        owner: Uuid,
        kind: &str,
        format: &str,
        name: &str,
        sha256: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO files (id, owner_id, kind, format, original_name, size_bytes, sha256, \
             storage_key, created_at) VALUES ($1, $2, $3, $4, $5, 1000, $6, $7, $8)",
        )
        .bind(id)
        .bind(owner)
        .bind(kind)
        .bind(format)
        .bind(name)
        .bind(sha256)
        .bind(format!("uploads/{owner}/{id}"))
        .bind(self.now())
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    /// A complete audio file of `owner`, written straight into the table.
    pub async fn insert_audio_file(&self, owner: Uuid, name: &str) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO files (id, owner_id, kind, format, original_name, size_bytes, sha256, \
             storage_key, created_at) VALUES ($1, $2, 'audio', 'wav', $3, 1000, $4, $5, $6)",
        )
        .bind(id)
        .bind(owner)
        .bind(name)
        .bind("0".repeat(64))
        .bind(format!("uploads/{owner}/{id}"))
        .bind(self.now())
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }
}

/// A clock that only moves when the test says so. It starts at the real time, so that links
/// signed by the file store (which reads the real clock) stay valid.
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

    pub fn fresh_key(self) -> Self {
        self.key(Uuid::now_v7())
    }
}

/// The service's router on a real database, with a file store of the test's choice.
pub struct Api {
    pub db: Db,
    pub state: Arc<AppState>,
    pub clock: Arc<ManualClock>,
    pub internal_key: InternalKey,
    pub memory: Option<Arc<MemoryStore>>,
    router: Router,
}

/// Where the test's S3 mock is, from the environment (`slot.py env`).
pub fn s3_settings(secret: &str) -> S3Settings {
    S3Settings {
        endpoint: test_support::env::require_env("S3_ENDPOINT").unwrap(),
        bucket: test_support::env::require_env("S3_TEST_BUCKET").unwrap(),
        region: "us-east-1".to_owned(),
        access_key_id: "s3mock".to_owned(),
        secret_access_key: secret.to_owned(),
    }
}

impl Api {
    /// The file store is in memory.
    pub async fn with_memory() -> Self {
        let memory = Arc::new(MemoryStore::new());
        Self::build(memory.clone(), Some(memory), 5 * MIB as u64).await
    }

    /// The file store is the local S3 mock.
    pub async fn with_s3() -> Self {
        let store = Arc::new(S3Store::new(&s3_settings("s3mock")));
        Self::build(store, None, 5 * MIB as u64).await
    }

    pub async fn build(
        objects: Arc<dyn ObjectStore>,
        memory: Option<Arc<MemoryStore>>,
        part_size_bytes: u64,
    ) -> Self {
        let db = Db::new().await;
        let clock = Arc::new(ManualClock::new());
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidV7Generator);
        let internal_key = InternalKey::development();
        let state = Arc::new(AppState {
            pool: db.pool.clone(),
            clock: clock.clone(),
            ids: ids.clone(),
            internal_key: internal_key.clone(),
            outbox: Outbox::with_sources(Service::Content, clock.clone(), ids),
            objects,
            part_size_bytes,
        });
        let router = router(state.clone());
        Self {
            db,
            state,
            clock,
            internal_key,
            memory,
            router,
        }
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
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
        let token = self.internal_key.sign(&claims).unwrap();
        request.header("X-Internal-Auth", &token)
    }

    /// A call from another service, with no user in the token.
    pub fn as_service(&self, request: Req, issuer: &str) -> Req {
        let claims = InternalClaims::for_service(issuer, &Uuid::now_v7().to_string(), self.now());
        let token = self.internal_key.sign(&claims).unwrap();
        request.header("X-Internal-Auth", &token)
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

    /// `createUpload` as `caller`.
    pub async fn create_upload(&self, caller: Caller, name: &str, size: usize, sha: &str) -> Reply {
        self.send(
            self.as_user(
                post("/api/v1/uploads")
                    .fresh_key()
                    .json(&serde_json::json!({
                        "filename": name,
                        "size_bytes": size,
                        "sha256": sha,
                        "purpose": "import",
                    })),
                caller,
            ),
        )
        .await
    }

    pub async fn complete(
        &self,
        caller: Caller,
        upload_id: &str,
        etags: &[(i64, String)],
    ) -> Reply {
        let list: Vec<Value> = etags
            .iter()
            .map(|(n, etag)| serde_json::json!({"n": n, "etag": etag}))
            .collect();
        self.send(
            self.as_user(
                post(&format!("/api/v1/uploads/{upload_id}/complete"))
                    .fresh_key()
                    .json(&serde_json::json!({"etags": list})),
                caller,
            ),
        )
        .await
    }

    pub async fn get_upload(&self, caller: Caller, upload_id: &str) -> Reply {
        self.send(self.as_user(get(&format!("/api/v1/uploads/{upload_id}")), caller))
            .await
    }

    pub async fn cancel(&self, caller: Caller, upload_id: &str) -> Reply {
        self.send(self.as_user(
            delete(&format!("/api/v1/uploads/{upload_id}")).fresh_key(),
            caller,
        ))
        .await
    }

    /// Sends one part to the link the service gave and returns its ETag.
    pub async fn put_part(&self, url: &str, bytes: &[u8]) -> String {
        if let Some(memory) = &self.memory {
            return memory.put_part(url, bytes).unwrap();
        }
        put_http(url, bytes).await
    }

    /// Asks for an upload, sends every part (`parts` in order) and completes it. Returns the
    /// answer of `complete` and the upload id.
    pub async fn upload_all(
        &self,
        caller: Caller,
        name: &str,
        parts: &[Vec<u8>],
        sha: &str,
    ) -> (Reply, String) {
        let size: usize = parts.iter().map(Vec::len).sum();
        let created = self.create_upload(caller, name, size, sha).await;
        assert_eq!(created.status, 201, "{}", created.text());
        let body = created.json();
        let upload_id = body["upload_id"].as_str().unwrap().to_owned();
        let links = body["parts"].as_array().unwrap();
        assert_eq!(links.len(), parts.len(), "{body}");
        let mut etags = Vec::new();
        for (index, bytes) in parts.iter().enumerate() {
            let url = links[index]["url"].as_str().unwrap();
            etags.push((
                i64::try_from(index).unwrap() + 1,
                self.put_part(url, bytes).await,
            ));
        }
        (self.complete(caller, &upload_id, &etags).await, upload_id)
    }
}

/// `PUT` of `bytes` to a presigned `http://` link. Returns the `ETag` header.
pub async fn put_http(url: &str, bytes: &[u8]) -> String {
    let rest = url.strip_prefix("http://").expect("an http link");
    let (host, path) = rest.split_once('/').expect("a path");
    let mut stream = TcpStream::connect(host).await.unwrap();
    let head = format!(
        "PUT /{path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(bytes).await.unwrap();
    let mut raw = Vec::new();
    tokio::time::timeout(StdDuration::from_secs(60), stream.read_to_end(&mut raw))
        .await
        .expect("the file store answered in time")
        .unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    assert!(text.starts_with("HTTP/1.1 200"), "put failed: {text}");
    text.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("etag")
                .then(|| value.trim().to_owned())
        })
        .expect("an ETag header")
}

/// `size` bytes that start with `head` and are zeros after it.
pub fn bytes_with_head(head: &[u8], size: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; size];
    bytes[..head.len()].copy_from_slice(head);
    bytes
}

pub fn sha(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

impl Api {
    pub async fn create_import(&self, caller: Caller, kind: &str, files: &[Uuid]) -> Reply {
        self.send(
            self.as_user(
                post("/api/v1/imports")
                    .fresh_key()
                    .json(&serde_json::json!({"kind": kind, "file_ids": files})),
                caller,
            ),
        )
        .await
    }

    pub async fn get_import(&self, caller: Caller, id: &str) -> Reply {
        self.send(self.as_user(get(&format!("/api/v1/imports/{id}")), caller))
            .await
    }

    pub async fn post_json(&self, caller: Caller, path: &str, body: &Value) -> Reply {
        self.send(self.as_user(post(path).fresh_key().json(body), caller))
            .await
    }

    pub async fn put_json(&self, caller: Caller, path: &str, body: &Value) -> Reply {
        self.send(self.as_user(put(path).fresh_key().json(body), caller))
            .await
    }

    pub async fn events(&self, subject: &str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT payload FROM outbox_events WHERE subject = $1 ORDER BY created_at, event_id",
        )
        .bind(subject)
        .fetch_all(&self.db.pool)
        .await
        .unwrap()
    }

    /// The `requested` events asked for `step`.
    pub async fn requested(&self, step: &str) -> Vec<Value> {
        self.events("content.import.requested.v1")
            .await
            .into_iter()
            .filter(|event| event["step"] == step)
            .collect()
    }

    pub async fn event_count(&self) -> i64 {
        self.db.count("SELECT count(*) FROM outbox_events").await
    }

    pub fn import_env(&self) -> content::store::imports::ImportEnv<'_> {
        content::store::imports::ImportEnv {
            ctx: Ctx {
                now: self.now(),
                ids: self.state.ids.as_ref(),
            },
            outbox: &self.state.outbox,
        }
    }

    /// The attempt and input hash the step runs with now.
    pub async fn step_run(&self, import_id: &str, step: &str) -> (i32, Vec<u8>) {
        let row: (i32, Option<Vec<u8>>) = sqlx::query_as(
            "SELECT attempt, input_hash FROM import_steps WHERE import_id = $1 AND name = $2",
        )
        .bind(Uuid::parse_str(import_id).unwrap())
        .bind(step)
        .fetch_one(&self.db.pool)
        .await
        .unwrap();
        (row.0, row.1.unwrap_or_default())
    }

    pub async fn step_status(&self, import_id: &str, step: &str) -> String {
        sqlx::query_scalar("SELECT status FROM import_steps WHERE import_id = $1 AND name = $2")
            .bind(Uuid::parse_str(import_id).unwrap())
            .bind(step)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    /// Plays the worker: reports `outcome` for the run the step has now.
    pub async fn report(
        &self,
        import_id: &str,
        step: content::domain::flow::Step,
        outcome: content::store::imports::Outcome,
    ) -> content::store::imports::Recorded {
        let (attempt, hash) = self.step_run(import_id, step.as_str()).await;
        self.report_run(import_id, step, attempt, &hash, outcome)
            .await
    }

    pub async fn report_run(
        &self,
        import_id: &str,
        step: content::domain::flow::Step,
        attempt: i32,
        hash: &[u8],
        outcome: content::store::imports::Outcome,
    ) -> content::store::imports::Recorded {
        let mut tx = self.db.pool.begin().await.unwrap();
        let recorded = content::store::imports::record_step_result_by_worker(
            &mut tx,
            self.import_env(),
            content::store::imports::StepReport {
                import_id: Uuid::parse_str(import_id).unwrap(),
                step,
                scope: "",
                attempt,
                input_hash: hash,
                outcome,
                problems: &[],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        recorded
    }

    /// The step is done with a result that names it.
    pub async fn finish(&self, import_id: &str, step: content::domain::flow::Step) {
        let result = if step == content::domain::flow::Step::TestsDetected {
            serde_json::json!({"tests": [
                {"n": 1, "printed_page": 8, "skills": ["listening", "reading"], "audio_matched": true},
                {"n": 2, "printed_page": 60, "skills": ["listening"], "audio_matched": false},
                {"n": 3, "printed_page": 110, "skills": ["reading"], "audio_matched": false},
                {"n": 4, "printed_page": 160, "skills": ["listening", "reading"], "audio_matched": true},
            ]})
        } else {
            serde_json::json!({"pages": 3})
        };
        let recorded = self
            .report(
                import_id,
                step,
                content::store::imports::Outcome::Done {
                    result,
                    output_hash: common_hash(step.as_str()),
                    warnings: 0,
                },
            )
            .await;
        assert_eq!(
            recorded,
            content::store::imports::Recorded::Applied,
            "{step:?}"
        );
    }
}

pub fn common_hash(text: &str) -> Vec<u8> {
    content::domain::canon::hash_json(&serde_json::json!(text))
}

// ---- finished tests and drafts, for the library, section and complete tests ----

use content::domain::answers::Source;
use content::domain::tree::{Answer, AudioFile, Group, Question, SectionContent, Skill};
use content::store::tree::{
    NewTest, create_test, create_test_set, lock_version, save_section_draft,
};

/// What a generated Listening section looks like: 40 questions in four parts of ten, each with
/// an `original` answer unless the spec says otherwise.
#[derive(Debug, Clone)]
pub struct TreeSpec {
    /// Question numbers left out.
    pub missing: Vec<i32>,
    /// Questions with no answer at all.
    pub unanswered: Vec<i32>,
    /// Questions whose only answer is the AI's.
    pub ai_only: Vec<i32>,
    /// Questions with an `original` and an `ai` answer.
    pub both: Vec<i32>,
    /// Questions that carry the flag `NEEDS_CHECK_OCR`.
    pub flagged: Vec<i32>,
    /// Parts that have an audio file.
    pub audio_parts: Vec<i32>,
    pub question_type: &'static str,
}

impl Default for TreeSpec {
    fn default() -> Self {
        Self {
            missing: Vec::new(),
            unanswered: Vec::new(),
            ai_only: Vec::new(),
            both: Vec::new(),
            flagged: Vec::new(),
            audio_parts: vec![1, 2, 3, 4],
            question_type: "form_completion",
        }
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

pub fn answer(source: Source, accepted: &[&str]) -> Answer {
    Answer {
        source,
        accepted: strings(accepted),
        note: None,
        created_by: None,
        answer_group: None,
    }
}

pub fn listening_content(spec: &TreeSpec, audio: &[(i32, Uuid)]) -> SectionContent {
    let mut content = SectionContent::default();
    for (part, file_id) in audio {
        content.audio.push(AudioFile {
            part: *part,
            position: 1,
            file_id: *file_id,
            duration_ms: Some(60_000),
        });
    }
    for part in 1..=4 {
        let first = (part - 1) * 10 + 1;
        let questions: Vec<Question> = (first..first + 10)
            .filter(|n| !spec.missing.contains(n))
            .map(|n| {
                let original = format!("a{n}");
                let ai = format!("ai{n}");
                let answers = if spec.unanswered.contains(&n) {
                    Vec::new()
                } else if spec.ai_only.contains(&n) {
                    vec![answer(Source::Ai, &[ai.as_str()])]
                } else if spec.both.contains(&n) {
                    vec![
                        answer(Source::Original, &[original.as_str()]),
                        answer(Source::Ai, &[ai.as_str()]),
                    ]
                } else {
                    vec![answer(Source::Original, &[original.as_str()])]
                };
                Question {
                    lineage_id: Uuid::now_v7(),
                    number: n,
                    part,
                    question_type: spec.question_type.to_owned(),
                    prompt: format!("Question {n}"),
                    body: serde_json::json!({}),
                    word_limit: None,
                    flags: if spec.flagged.contains(&n) {
                        vec!["NEEDS_CHECK_OCR".to_owned()]
                    } else {
                        Vec::new()
                    },
                    answers,
                    evidence: None,
                }
            })
            .collect();
        content.groups.push(Group {
            part,
            position: part,
            kind: spec.question_type.to_owned(),
            instruction: "Write ONE WORD.".to_owned(),
            shared_text: None,
            options: None,
            first_question: first,
            last_question: first + 9,
            questions,
        });
    }
    content
}

pub struct Seeded {
    pub test_id: Uuid,
    pub version_id: Uuid,
    pub audio: Vec<Uuid>,
}

pub struct SeedTest<'a> {
    pub title: &'a str,
    pub source_kind: &'a str,
    pub test_set_id: Option<Uuid>,
    pub number: Option<i32>,
    pub import_id: Option<Uuid>,
    pub spec: &'a TreeSpec,
}

impl<'a> SeedTest<'a> {
    pub fn new(title: &'a str, spec: &'a TreeSpec) -> Self {
        Self {
            title,
            source_kind: "user_upload",
            test_set_id: None,
            number: None,
            import_id: None,
            spec,
        }
    }
}

impl Api {
    /// A draft Listening section of `owner`.
    pub async fn seed_draft(&self, owner: Uuid, seed: &SeedTest<'_>) -> Seeded {
        let mut audio = Vec::new();
        for part in &seed.spec.audio_parts {
            audio.push((*part, self.db.insert_audio_file(owner, "part.wav").await));
        }
        let content = listening_content(seed.spec, &audio);
        self.seed_content(owner, seed, &content, audio).await
    }

    /// A draft Listening section with the given tree.
    pub async fn seed_content(
        &self,
        owner: Uuid,
        seed: &SeedTest<'_>,
        content: &SectionContent,
        audio: Vec<(i32, Uuid)>,
    ) -> Seeded {
        let ctx = self.db.ctx();
        let mut tx = self.db.pool.begin().await.unwrap();
        let test_id = create_test(
            &mut tx,
            ctx,
            owner,
            &NewTest {
                title: seed.title,
                source_kind: seed.source_kind,
                test_set_id: seed.test_set_id,
                number: seed.number,
            },
        )
        .await
        .unwrap();
        let saved = save_section_draft(
            &mut tx,
            ctx,
            owner,
            test_id,
            Skill::Listening,
            seed.import_id,
            content,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Seeded {
            test_id,
            version_id: saved.version_id,
            audio: audio.into_iter().map(|(_, id)| id).collect(),
        }
    }

    /// A draft section added to a test that already exists.
    pub async fn seed_section(
        &self,
        owner: Uuid,
        test_id: Uuid,
        skill: Skill,
        import_id: Option<Uuid>,
        content: &SectionContent,
    ) -> Uuid {
        let mut tx = self.db.pool.begin().await.unwrap();
        let saved = save_section_draft(
            &mut tx,
            self.db.ctx(),
            owner,
            test_id,
            skill,
            import_id,
            content,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        saved.version_id
    }

    /// A finished test: its section is locked and the test is complete.
    pub async fn seed_complete(&self, owner: Uuid, seed: &SeedTest<'_>) -> Seeded {
        let seeded = self.seed_draft(owner, seed).await;
        let mut tx = self.db.pool.begin().await.unwrap();
        lock_version(&mut tx, self.db.ctx(), owner, seeded.version_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
            .bind(seeded.test_id)
            .execute(&self.db.pool)
            .await
            .unwrap();
        seeded
    }

    pub async fn seed_set(&self, owner: Uuid, title: &str) -> Uuid {
        let mut tx = self.db.pool.begin().await.unwrap();
        let id = create_test_set(&mut tx, self.db.ctx(), owner, title, "user_upload")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// An import of `owner` that has reached the preview.
    pub async fn import_in_preview(&self, owner: Caller) -> Uuid {
        let digest = format!("{}{}", Uuid::now_v7().simple(), Uuid::now_v7().simple());
        let pdf = self
            .db
            .insert_file(owner.user_id, "pdf", "pdf", "t.pdf", &digest[..64])
            .await;
        let reply = self.create_import(owner, "test", &[pdf]).await;
        assert_eq!(reply.status, 202, "{}", reply.text());
        let id = Uuid::parse_str(reply.json()["id"].as_str().unwrap()).unwrap();
        sqlx::query("UPDATE imports SET state = 'preview' WHERE id = $1")
            .bind(id)
            .execute(&self.db.pool)
            .await
            .unwrap();
        id
    }

    pub async fn section_get(&self, caller: Caller, import: Uuid, skill: &str) -> Reply {
        self.send(self.as_user(
            get(&format!("/api/v1/imports/{import}/sections/{skill}")),
            caller,
        ))
        .await
    }

    pub async fn section_patch(
        &self,
        caller: Caller,
        import: Uuid,
        skill: &str,
        if_match: Option<&str>,
        ops: &Value,
    ) -> Reply {
        self.section_patch_keyed(caller, import, skill, if_match, ops, Uuid::now_v7())
            .await
    }

    pub async fn section_patch_keyed(
        &self,
        caller: Caller,
        import: Uuid,
        skill: &str,
        if_match: Option<&str>,
        ops: &Value,
        key: Uuid,
    ) -> Reply {
        let mut request = patch(&format!("/api/v1/imports/{import}/sections/{skill}"))
            .key(key)
            .json(&serde_json::json!({"ops": ops}));
        if let Some(value) = if_match {
            request = request.header("If-Match", value);
        }
        self.send(self.as_user(request, caller)).await
    }

    pub async fn section_undo(&self, caller: Caller, import: Uuid, skill: &str) -> Reply {
        self.send(
            self.as_user(
                post(&format!("/api/v1/imports/{import}/sections/{skill}/undo"))
                    .fresh_key()
                    .json(&serde_json::json!({})),
                caller,
            ),
        )
        .await
    }

    pub async fn complete_import(
        &self,
        caller: Caller,
        import: Uuid,
        confirm: bool,
        key: Uuid,
    ) -> Reply {
        self.send(
            self.as_user(
                post(&format!("/api/v1/imports/{import}/complete"))
                    .key(key)
                    .json(
                        &serde_json::json!({"visibility": "private", "confirm_warnings": confirm}),
                    ),
                caller,
            ),
        )
        .await
    }
}

/// The question `number` of the preview body.
pub fn question_of(preview: &Value, number: i64) -> Value {
    preview["questions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|question| question["number"] == number)
        .cloned()
        .unwrap_or(Value::Null)
}

pub fn op_id() -> String {
    Uuid::now_v7().to_string()
}

// ---- labels, classification, trash and AI lessons ----

use std::sync::atomic::{AtomicUsize, Ordering};

use content::ai_media::fake::ScriptedAiMedia;
use content::driver::Driver;
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::{Layer, Registry};

/// Counts the statements the database layer logs while it is installed.
struct StatementCounter(Arc<AtomicUsize>);

impl<S: Subscriber> Layer<S> for StatementCounter {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if event.metadata().target() == "sqlx::query" {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Runs `work` and tells how many statements it sent. Only for tests that run on the current
/// thread (the default of `#[tokio::test]`).
pub async fn count_statements<T>(work: impl std::future::Future<Output = T>) -> (T, usize) {
    let counter = Arc::new(AtomicUsize::new(0));
    let subscriber = Registry::default().with(StatementCounter(counter.clone()));
    let guard = tracing::subscriber::set_default(subscriber);
    let value = work.await;
    drop(guard);
    (value, counter.load(Ordering::SeqCst))
}

pub const JOB_WAIT: StdDuration = StdDuration::from_secs(600);

impl Api {
    /// `GET /api/v1/tests?<query>` as `caller`.
    pub async fn list_tests(&self, caller: Caller, query: &str) -> Reply {
        self.send(self.as_user(get(&format!("/api/v1/tests?{query}")), caller))
            .await
    }

    pub async fn get_test_as(&self, caller: Caller, id: Uuid) -> Reply {
        self.send(self.as_user(get(&format!("/api/v1/tests/{id}")), caller))
            .await
    }

    pub async fn patch_test(&self, caller: Caller, id: Uuid, body: &Value) -> Reply {
        self.send(self.as_user(
            patch(&format!("/api/v1/tests/{id}")).fresh_key().json(body),
            caller,
        ))
        .await
    }

    pub async fn delete_test_as(&self, caller: Caller, id: Uuid) -> Reply {
        self.send(self.as_user(delete(&format!("/api/v1/tests/{id}")).fresh_key(), caller))
            .await
    }

    pub async fn restore_test_as(&self, caller: Caller, id: Uuid) -> Reply {
        self.send(self.as_user(
            post(&format!("/api/v1/trash/tests/{id}/restore")).fresh_key(),
            caller,
        ))
        .await
    }

    pub async fn trash_as(&self, caller: Caller) -> Reply {
        self.send(self.as_user(get("/api/v1/trash/tests"), caller))
            .await
    }

    /// The ids of the items of a list answer, in order.
    pub fn ids_of(reply: &Reply) -> Vec<Uuid> {
        reply.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| Uuid::parse_str(item["id"].as_str().unwrap()).unwrap())
            .collect()
    }

    /// A label row written straight into the table.
    pub async fn put_label(
        &self,
        test_id: Uuid,
        field: &str,
        part: i16,
        first_question: i16,
        source: &str,
        value: &str,
    ) {
        let skill = if field == "topic" { "" } else { "listening" };
        sqlx::query(
            "INSERT INTO test_labels (test_id, field, skill, part, first_question, source, value, \
             confidence, taxonomy_version, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, 1, $8)",
        )
        .bind(test_id)
        .bind(field)
        .bind(skill)
        .bind(part)
        .bind(first_question)
        .bind(source)
        .bind(value)
        .bind(self.db.now())
        .execute(&self.db.pool)
        .await
        .unwrap();
    }

    /// A row of `section_done` for a user and a section, written straight into the table.
    pub async fn mark_done(&self, user: Uuid, section_id: Uuid, skill: &str) {
        sqlx::query(
            "INSERT INTO section_done (user_id, attempt_id, section_id, skill, mode, graded_at) \
             VALUES ($1, $2, $3, $4, 'exam', $5)",
        )
        .bind(user)
        .bind(Uuid::now_v7())
        .bind(section_id)
        .bind(skill)
        .bind(self.db.now())
        .execute(&self.db.pool)
        .await
        .unwrap();
    }

    pub async fn section_of(&self, test_id: Uuid) -> Uuid {
        sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1 AND skill = 'listening'")
            .bind(test_id)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    /// A driver that talks to `ai`, on the clock of the API.
    pub fn driver_with(&self, ai: Arc<ScriptedAiMedia>) -> Driver {
        Driver::new(
            self.db.pool.clone(),
            self.clock.clone(),
            self.state.ids.clone(),
            ai,
            JOB_WAIT,
        )
    }

    /// A finished test with the Listening section of `spec`.
    pub async fn finished_test(&self, owner: Caller, title: &str, spec: &TreeSpec) -> Seeded {
        self.seed_complete(owner.user_id, &SeedTest::new(title, spec))
            .await
    }
}
