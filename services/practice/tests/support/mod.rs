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
use common::events::{Clock, IdGenerator, Outbox, UuidV7Generator};
use practice::app::{AppState, router};
use practice::content::fake::FakeContent;
use serde_json::{Value, json};
use sqlx::PgPool;
use test_support::postgres::TestDatabase;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

/// A database with the `practice` account and all migrations of this service applied.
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
                credentials: &[ServiceCredential::development(Service::Practice)],
            },
        )
        .await
        .unwrap();
        drop(admin);
        let options = db.options_for(
            Service::Practice.account(),
            &ServiceCredential::development(Service::Practice).password,
        );
        let pool = connect_with(options, Service::Practice).await.unwrap();
        run_service_migrations(&pool, &practice::migrator())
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
        let mut now = self.0.lock().unwrap();
        *now += Duration::seconds(seconds);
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

    pub fn key(self, key: Uuid) -> Self {
        self.header("Idempotency-Key", &key.to_string())
    }

    pub fn fresh_key(self) -> Self {
        self.key(Uuid::now_v7())
    }
}

/// The service's router on a real database, with a scripted `content`.
pub struct Api {
    pub db: Db,
    pub state: Arc<AppState>,
    pub clock: Arc<ManualClock>,
    pub content: Arc<FakeContent>,
    pub internal_key: InternalKey,
    router: Router,
}

impl Api {
    pub async fn new() -> Self {
        let db = Db::new().await;
        let clock = Arc::new(ManualClock::new());
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidV7Generator);
        let content = Arc::new(FakeContent::new());
        let internal_key = InternalKey::development();
        let state = Arc::new(AppState {
            pool: db.pool.clone(),
            clock: clock.clone(),
            ids: ids.clone(),
            internal_key: internal_key.clone(),
            content: content.clone(),
            outbox: Outbox::with_sources(Service::Practice, clock.clone(), ids),
        });
        let router = router(state.clone());
        Self {
            db,
            state,
            clock,
            content,
            internal_key,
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

    pub fn as_service(&self, request: Req) -> Req {
        self.as_service_from(request, "content")
    }

    /// A call from the service `issuer`.
    pub fn as_service_from(&self, request: Req, issuer: &str) -> Req {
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

    pub async fn call(&self, caller: Caller, request: Req) -> Reply {
        self.send(self.as_user(request, caller)).await
    }

    /// Makes the fake content answer with an exam-ready snapshot of `section_id`.
    pub fn serve_snapshot(&self, section_id: Uuid) -> Value {
        let snapshot = snapshot_of(section_id, &[1, 2, 3, 4]);
        self.content.answer(Ok(snapshot.clone()));
        snapshot
    }

    pub async fn create_exam(&self, caller: Caller, section_id: Uuid, device: &str) -> Reply {
        self.call(caller, create_request(section_id, device).fresh_key())
            .await
    }

    /// A create call for a new section.
    pub async fn open_exam_reply(&self, caller: Caller) -> Reply {
        let section_id = Uuid::now_v7();
        self.serve_snapshot(section_id);
        self.create_exam(caller, section_id, "Chrome").await
    }

    /// An exam for a new section; returns the created body.
    pub async fn open_exam(&self, caller: Caller) -> Value {
        let reply = self.open_exam_reply(caller).await;
        assert_eq!(reply.status, 201, "{}", reply.text());
        reply.json()
    }

    pub async fn content_of(&self, caller: Caller, attempt_id: &str) -> Reply {
        self.call(
            caller,
            get(&format!("/api/v1/attempts/{attempt_id}/content")),
        )
        .await
    }

    pub async fn status_of(&self, caller: Caller, attempt_id: &str) -> Reply {
        self.call(caller, get(&format!("/api/v1/attempts/{attempt_id}")))
            .await
    }

    pub async fn claim(&self, caller: Caller, attempt_id: &str, device: &str) -> Reply {
        self.call(
            caller,
            post(&format!("/api/v1/attempts/{attempt_id}/claim"))
                .fresh_key()
                .json(&json!({"device_name": device})),
        )
        .await
    }

    pub async fn save(
        &self,
        caller: Caller,
        attempt_id: &str,
        token: &str,
        ops: &[Value],
    ) -> Reply {
        self.call(
            caller,
            patch(&format!("/api/v1/attempts/{attempt_id}/responses"))
                .fresh_key()
                .json(&json!({"lease_token": token, "ops": ops})),
        )
        .await
    }

    pub async fn sync(&self, caller: Caller, items: &[Value]) -> Reply {
        self.call(
            caller,
            post("/api/v1/sync/attempts")
                .fresh_key()
                .json(&json!({"items": items})),
        )
        .await
    }

    pub async fn put_annotations(
        &self,
        caller: Caller,
        attempt_id: &str,
        token: &str,
        version: i64,
        items: &Value,
    ) -> Reply {
        self.call(
            caller,
            put(&format!("/api/v1/attempts/{attempt_id}/annotations"))
                .fresh_key()
                .json(&json!({"lease_token": token, "version": version, "items": items})),
        )
        .await
    }

    pub async fn get_annotations(&self, caller: Caller, attempt_id: &str) -> Reply {
        self.call(
            caller,
            get(&format!("/api/v1/attempts/{attempt_id}/annotations")),
        )
        .await
    }
}

pub fn create_request(section_id: Uuid, device: &str) -> Req {
    post("/api/v1/attempts").json(&json!({
        "mode": "exam",
        "target": {"type": "section", "id": section_id},
        "options": {"device_name": device},
    }))
}

/// What content answers for a full Listening section: 40 questions, audio for `parts`.
pub fn snapshot_of(section_id: Uuid, parts_with_audio: &[u8]) -> Value {
    let questions: Vec<Value> = (1..=40u32)
        .map(|n| {
            let mut question = json!({
                "id": Uuid::now_v7(),
                "number": n,
                "part": (n - 1) / 10 + 1,
                "question_type": if n == 39 || n == 40 { "multiple_choice_many" } else { "note_completion" },
                "prompt": format!("Question {n}"),
                "word_limit": {"words": 2, "numbers": 1},
            });
            if n == 39 || n == 40 {
                question["group"] = json!({
                    "id": Uuid::from_u128(0x39),
                    "questions": [39, 40],
                    "order": "any",
                });
            }
            question
        })
        .collect();
    let audio: Vec<Value> = parts_with_audio
        .iter()
        .map(|part| {
            json!({
                "part": part,
                "media_id": Uuid::now_v7(),
                "duration_ms": 615_000,
                "sha256": "b".repeat(64),
                "segments": [
                    {"kind": "audio", "source_start_ms": 0, "source_end_ms": 600_000,
                     "play_start_ms": 0, "duration_ms": 600_000},
                    {"kind": "silence", "play_start_ms": 600_000, "duration_ms": 15_000},
                ],
            })
        })
        .collect();
    json!({
        "version_id": Uuid::now_v7(),
        "test_id": Uuid::now_v7(),
        "section_id": section_id,
        "skill": "listening",
        "parts": [{"part": 1, "title": "Part 1"}, {"part": 2}, {"part": 3}, {"part": 4}],
        "audio": audio,
        "questions": questions,
    })
}

/// An answer operation.
pub fn op(question_id: &str, seq: i64, value: Value, ts: OffsetDateTime) -> Value {
    json!({
        "op_id": Uuid::now_v7(),
        "seq": seq,
        "question_id": question_id,
        "value": value,
        "client_ts": ts.format(&time::format_description::well_known::Rfc3339).unwrap(),
    })
}

/// The ids of the questions of an attempt, in number order, from its content.
pub async fn question_ids(api: &Api, caller: Caller, attempt_id: &str) -> Vec<String> {
    let content = api.content_of(caller, attempt_id).await;
    assert_eq!(content.status, 200, "{}", content.text());
    let mut questions = content.json()["questions"].as_array().unwrap().clone();
    questions.sort_by_key(|q| q["number"].as_i64().unwrap());
    questions
        .iter()
        .map(|q| q["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Moves the attempt to `submitted` through the state machine (the submit call comes later).
pub async fn submit_by_store(api: &Api, attempt_id: &str) {
    use practice::domain::state::{Event, SubmitReason};
    let id = Uuid::parse_str(attempt_id).unwrap();
    let now = api.now();
    for event in [
        Event::SoundCheckPassed,
        Event::AudioReady,
        Event::ExamStarted,
        Event::Submit(SubmitReason::User),
    ] {
        let mut tx = api.db.pool.begin().await.unwrap();
        practice::store::attempts::apply_event(&mut tx, id, event, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

/// What content says is right: question `n` is `a{n}`; questions 39 and 40 are an "either
/// order" group with the set `north`, `south`.
pub fn answers_body(snapshot: &Value) -> Value {
    let version_id = snapshot["version_id"].clone();
    let items: Vec<Value> = snapshot["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|question| {
            let number = question["number"].as_i64().unwrap();
            let mut item = json!({
                "question_id": question["id"],
                "number": number,
                "accepted": [format!("a{number}")],
                "source": "original",
                "rule": "exact_case_insensitive",
            });
            if number >= 39 {
                item["accepted"] = json!([if number == 39 { "north" } else { "south" }]);
                item["group"] = json!({
                    "id": Uuid::from_u128(0x39),
                    "questions": [39, 40],
                    "accepted_set": ["north", "south"],
                    "order": "any",
                });
            }
            item
        })
        .collect();
    json!({"version_id": version_id, "items": items})
}

/// An exam in progress.
#[derive(Clone)]
pub struct Exam {
    pub caller: Caller,
    pub id: String,
    pub token: String,
    pub questions: Vec<String>,
    pub snapshot: Value,
    pub audio_total_ms: i64,
}

impl Exam {
    pub fn uuid(&self) -> Uuid {
        Uuid::parse_str(&self.id).unwrap()
    }
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

impl Api {
    /// An attempt in `sound_check` with content ready to give the keys.
    pub async fn new_exam(&self, caller: Caller) -> Exam {
        let section = Uuid::now_v7();
        let snapshot = self.serve_snapshot(section);
        self.content.answer_answers(Ok(answers_body(&snapshot)));
        let created = self.create_exam(caller, section, "Chrome").await;
        assert_eq!(created.status, 201, "{}", created.text());
        let body = created.json();
        let id = body["id"].as_str().unwrap().to_owned();
        let questions = question_ids(self, caller, &id).await;
        let audio_total_ms = snapshot["audio"]
            .as_array()
            .unwrap()
            .iter()
            .map(|audio| audio["duration_ms"].as_i64().unwrap())
            .sum();
        Exam {
            caller,
            id,
            token: body["lease_token"].as_str().unwrap().to_owned(),
            questions,
            snapshot,
            audio_total_ms,
        }
    }

    /// Like `new_exam`, with the snapshot and the keys changed first, and the events to
    /// `listening` sent.
    pub async fn started_custom(
        &self,
        caller: Caller,
        edit_snapshot: impl FnOnce(&mut Value),
        edit_answers: impl FnOnce(&mut Value),
    ) -> Exam {
        let section = Uuid::now_v7();
        let mut snapshot = snapshot_of(section, &[1, 2, 3, 4]);
        edit_snapshot(&mut snapshot);
        self.content.answer(Ok(snapshot.clone()));
        let mut answers = answers_body(&snapshot);
        edit_answers(&mut answers);
        self.content.answer_answers(Ok(answers));
        let created = self.create_exam(caller, section, "Chrome").await;
        assert_eq!(created.status, 201, "{}", created.text());
        let body = created.json();
        let id = body["id"].as_str().unwrap().to_owned();
        let questions = question_ids(self, caller, &id).await;
        let exam = Exam {
            caller,
            id,
            token: body["lease_token"].as_str().unwrap().to_owned(),
            questions,
            snapshot,
            audio_total_ms: 4 * 615_000,
        };
        for (seq, kind) in [
            (1, "sound_check_passed"),
            (2, "audio_ready"),
            (3, "exam_started"),
        ] {
            let reply = self.event(&exam, kind, seq).await;
            assert_eq!(reply.status, 200, "{kind}: {}", reply.text());
        }
        exam
    }

    /// `GET /api/v1/attempts/{id}/result` as the owner of the exam.
    pub async fn result(&self, exam: &Exam) -> Reply {
        self.result_as(exam.caller, &exam.id).await
    }

    pub async fn result_as(&self, caller: Caller, attempt_id: &str) -> Reply {
        self.call(
            caller,
            get(&format!("/api/v1/attempts/{attempt_id}/result")),
        )
        .await
    }

    /// An attempt in `listening`: the three events sent with seq 1, 2 and 3.
    pub async fn started_exam(&self, caller: Caller) -> Exam {
        let exam = self.new_exam(caller).await;
        for (seq, kind) in [
            (1, "sound_check_passed"),
            (2, "audio_ready"),
            (3, "exam_started"),
        ] {
            let reply = self.event(&exam, kind, seq).await;
            assert_eq!(reply.status, 200, "{kind}: {}", reply.text());
        }
        exam
    }

    pub async fn event(&self, exam: &Exam, kind: &str, seq: i64) -> Reply {
        self.call(
            exam.caller,
            post(&format!("/api/v1/attempts/{}/events", exam.id)).json(&json!({
                "lease_token": exam.token,
                "type": kind,
                "client_ts": rfc3339(self.now()),
                "seq": seq,
            })),
        )
        .await
    }

    pub async fn heartbeat(&self, exam: &Exam, position: Option<i64>) -> Reply {
        let mut body = json!({"lease_token": exam.token});
        if let Some(position) = position {
            body["audio_pos_ms"] = json!(position);
        }
        self.call(
            exam.caller,
            post(&format!("/api/v1/attempts/{}/heartbeat", exam.id)).json(&body),
        )
        .await
    }

    pub async fn leave(&self, exam: &Exam) -> Reply {
        self.call(
            exam.caller,
            post(&format!("/api/v1/attempts/{}/leave", exam.id))
                .json(&json!({"lease_token": exam.token})),
        )
        .await
    }

    pub async fn submit(&self, exam: &Exam, reason: &str, final_ops: &[Value]) -> Reply {
        let mut body = json!({"lease_token": exam.token, "reason": reason});
        if !final_ops.is_empty() {
            body["final_ops"] = json!(final_ops);
        }
        self.call(
            exam.caller,
            post(&format!("/api/v1/attempts/{}/submit", exam.id)).json(&body),
        )
        .await
    }

    /// One column of the attempt row, as text.
    pub async fn column(&self, exam: &Exam, column: &'static str) -> Option<String> {
        let sql = match column {
            "left_at" => "SELECT left_at::text FROM attempts WHERE id = $1",
            "graded_at" => "SELECT graded_at::text FROM attempts WHERE id = $1",
            "started_at" => "SELECT started_at::text FROM attempts WHERE id = $1",
            "submitted_at" => "SELECT submitted_at::text FROM attempts WHERE id = $1",
            "grade_retry_at" => "SELECT grade_retry_at::text FROM attempts WHERE id = $1",
            other => panic!("no query for the column {other}"),
        };
        sqlx::query_scalar(sql)
            .bind(exam.uuid())
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    pub async fn deadline(&self, exam: &Exam) -> OffsetDateTime {
        sqlx::query_scalar("SELECT deadline_at FROM attempts WHERE id = $1")
            .bind(exam.uuid())
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    pub async fn outbox_names(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT subject FROM outbox_events ORDER BY created_at, event_id")
            .fetch_all(&self.db.pool)
            .await
            .unwrap()
    }

    /// A right answer for question `number` (1-based).
    pub fn right(&self, exam: &Exam, number: usize, seq: i64) -> Value {
        op(
            &exam.questions[number - 1],
            seq,
            json!(format!("a{number}")),
            self.now(),
        )
    }
}
