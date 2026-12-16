//! Both services together: `content` drives an import, `ai-media` runs the jobs with scripted
//! models and a scripted speech engine, and the events of ai-media go back to `content`. Nothing
//! here talks to a real model, a real speech engine or the network.
#![cfg(test)]

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::adapters::stt::{SttEngine, SttOptions};
use ai_media::domain::codes::{JobCode, ProviderError};
use ai_media::domain::output::{JobMeta, JobOutput};
use ai_media::domain::tokens::tokenize;
use ai_media::domain::transcript::{Transcript, Word};
use ai_media::handlers::align::AlignHandler;
use ai_media::handlers::page_roles::PageRolesHandler;
use ai_media::handlers::recognize::RecognizeHandler;
use ai_media::handlers::stt_words::SttWordsHandler;
use ai_media::handlers::transcript::TranscriptHandler;
use ai_media::worker::Registry;
use common::auth::InternalClaims;
use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_service_migrations,
};
use common::events::{Clock, Delivery, EventContext, Outbox, UuidV7Generator, handle_delivery};
use content::ai_media::{AiMedia, ClientError, JobResult, NewJob, ResultWarning};
use content::domain::flow::ImportKind;
use content::driver::Driver;
use content::driver::events::{CONSUMER, JobEvents};
use content::store::Ctx;
use content::store::imports::{ImportEnv, MapEntry, NewImport, create_import, set_audio_map};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::listening::{fixture_file, fixture_reply};
use support::{Api, FnHandler, post};
use test_support::postgres::TestDatabase;
use uuid::Uuid;

const PAGES: i64 = 12;
const QR_PAGE: i64 = 4;

fn role_of(page: i64) -> &'static str {
    match page {
        1 => "cover",
        2 => "insert",
        3..=6 => "listening_questions",
        7 => "listening_answers",
        8..=12 => "listening_transcript",
        _ => "other",
    }
}

/// Each part's audio file holds its number first; a second byte of 0xFF marks a corrupt file.
struct PartStt {
    parts: BTreeMap<u8, Transcript>,
}

impl SttEngine for PartStt {
    fn provider(&self) -> &'static str {
        "fake"
    }

    fn transcribe<'a>(
        &'a self,
        audio: &'a std::path::Path,
        _options: &'a SttOptions,
    ) -> BoxFuture<'a, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            let bytes =
                std::fs::read(audio).map_err(|_| ProviderError::permanent(JobCode::SttFailed))?;
            if bytes.get(1) == Some(&0xff) {
                return Err(ProviderError::permanent(JobCode::SttFailed));
            }
            bytes
                .first()
                .and_then(|part| self.parts.get(part))
                .cloned()
                .ok_or_else(|| ProviderError::permanent(JobCode::SttFailed))
        })
    }
}

/// The words a speech engine would hear: the text of the part, 300 ms a word.
fn heard() -> BTreeMap<u8, Transcript> {
    let transcripts = fixture_file("transcripts.json");
    let mut parts = BTreeMap::new();
    for part in transcripts["parts"].as_array().unwrap() {
        let number = u8::try_from(part["number"].as_i64().unwrap()).unwrap();
        let mut words = Vec::new();
        for sentence in part["sentences"].as_array().unwrap() {
            for token in tokenize(sentence["text"].as_str().unwrap()) {
                let start = u64::try_from(words.len()).unwrap() * 300;
                words.push(Word {
                    text: token,
                    start_ms: start,
                    end_ms: start + 250,
                    confidence: 0.9,
                });
            }
        }
        let duration_ms = u64::try_from(words.len()).unwrap() * 300 + 1000;
        parts.insert(
            number,
            Transcript {
                language: "en".to_owned(),
                duration_ms,
                words,
                provider: "fake".to_owned(),
                model: "medium.en".to_owned(),
            },
        );
    }
    parts
}

fn page_split_output() -> Value {
    let pages: Vec<Value> = (1..=PAGES)
        .map(|n| {
            let qr = if n == QR_PAGE {
                json!([{"x": 1, "y": 1, "w": 10, "h": 10}])
            } else {
                json!([])
            };
            json!({"n": n, "printed": if n > 2 { json!((n - 2).to_string()) } else { Value::Null },
                "number_source": if n > 2 { "read" } else { "none" }, "rotation": 0,
                "has_text": true, "qr": qr, "clean": n == QR_PAGE})
        })
        .collect();
    json!({"pages_total": PAGES, "scan": {"state": "clean", "engine": "builtin"}, "pages": pages})
}

/// The replies of the model in the order the flow asks: page roles, the section, then one per
/// transcript page.
fn llm_script() -> Vec<String> {
    let roles: Vec<Value> = (1..=PAGES)
        .map(|n| json!({"index": n, "role": role_of(n)}))
        .collect();
    let transcripts = fixture_file("transcripts.json");
    let mut flat: Vec<Value> = Vec::new();
    for part in transcripts["parts"].as_array().unwrap() {
        for (index, sentence) in part["sentences"].as_array().unwrap().iter().enumerate() {
            flat.push(json!({
                "text": sentence["text"], "speaker": sentence["speaker"],
                "underlined": sentence["underlined"], "margin_numbers": sentence["evidence_for"],
                "part_starts": if index == 0 { part["number"].clone() } else { Value::Null },
            }));
        }
    }
    let mut replies = vec![
        json!({"pages": roles}).to_string(),
        fixture_reply().to_string(),
    ];
    for chunk in flat.chunks(17) {
        replies.push(json!({"sentences": chunk}).to_string());
    }
    replies
}

/// Calls the router of ai-media the way the gateway-less internal call would.
struct Bridge {
    api: Arc<Api>,
}

impl AiMedia for Bridge {
    fn create_job<'a>(&'a self, job: &'a NewJob) -> BoxFuture<'a, Result<Uuid, ClientError>> {
        Box::pin(async move {
            let body = json!({
                "kind": job.kind, "priority": "now", "dedupe_key": job.dedupe_key,
                "resource": {"type": job.resource_type, "id": job.resource_id},
                "user_id": job.user_id, "input": job.input,
            });
            let claims = InternalClaims::for_service("content", "trace", self.api.now());
            let token = self.api.internal_key.sign(&claims).unwrap();
            let request = post("/internal/v1/jobs")
                .key(job.idempotency_key)
                .header("X-Internal-Auth", &token)
                .json(&body);
            let reply = self.api.send(request).await;
            if reply.status != 202 {
                return Err(ClientError::Permanent);
            }
            Uuid::parse_str(reply.json()["job_id"].as_str().unwrap_or_default())
                .map_err(|_| ClientError::Permanent)
        })
    }

    fn result<'a>(
        &'a self,
        job_id: Uuid,
        _import_id: Uuid,
    ) -> BoxFuture<'a, Result<JobResult, ClientError>> {
        Box::pin(async move {
            let reply = self.api.result("content", job_id).await;
            match reply.status {
                200 => {
                    let body = reply.json();
                    let warnings = body["warnings"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|w| ResultWarning {
                            path: w["path"].as_str().unwrap().to_owned(),
                            code: w["code"].as_str().unwrap().to_owned(),
                        })
                        .collect();
                    Ok(JobResult {
                        schema: body["schema"].as_str().unwrap().to_owned(),
                        output: Some(body["output"].clone()).filter(|v| !v.is_null()),
                        warnings,
                    })
                }
                409 => Err(ClientError::Retryable),
                _ => Err(ClientError::Permanent),
            }
        })
    }
}

struct Both {
    api: Arc<Api>,
    content: PgPool,
    _content_db: TestDatabase,
    driver: Driver,
    worker: ai_media::worker::Worker,
    user: Uuid,
    import: Uuid,
    seen: std::sync::Mutex<BTreeSet<(String, Uuid)>>,
}

async fn content_pool() -> (TestDatabase, PgPool) {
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
    (db, pool)
}

impl Both {
    /// A test import of one PDF and four audio files; `corrupt` names a part whose audio is bad.
    async fn new(corrupt: Option<u8>) -> Self {
        let api = Arc::new(Api::new().await);
        let (content_db, pool) = content_pool().await;
        let user = Uuid::now_v7();
        let store = Arc::new(MemoryStore::new());
        let tmp = std::env::temp_dir().join(format!("flow-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&tmp).unwrap();
        let llm = Arc::new(ScriptedLlm::new(llm_script().into_iter().map(Ok).collect()));
        let adapters = Arc::new(
            AdapterSet::fake()
                .with_llm(llm)
                .with_stt(Arc::new(PartStt { parts: heard() })),
        );
        let registry = Registry::new()
            .with(
                "import.page_split",
                FnHandler::of(|context| async move {
                    Ok(JobOutput {
                        schema: "page_split@1".to_owned(),
                        meta: JobMeta::new("sandbox", "page_split", None, "local", context.attempt),
                        output: Some(page_split_output()),
                        warnings: Vec::new(),
                    })
                }),
            )
            .with(
                "import.page_roles",
                Arc::new(PageRolesHandler::new(store.clone(), adapters.clone())),
            )
            .with(
                "import.ocr",
                Arc::new(RecognizeHandler::new(store.clone(), adapters.clone())),
            )
            .with(
                "import.transcript",
                Arc::new(TranscriptHandler::new(store.clone(), adapters.clone())),
            )
            .with("import.align", Arc::new(AlignHandler::new(store.clone())))
            .with(
                "stt.words",
                Arc::new(SttWordsHandler::new(store.clone(), adapters, tmp)),
            );
        let worker = api.worker(registry);
        let clock = Arc::new(common::events::SystemClock);
        let ids: Arc<dyn common::events::IdGenerator> = Arc::new(UuidV7Generator);
        let driver = Driver::new(
            pool.clone(),
            clock.clone(),
            ids.clone(),
            Arc::new(Bridge { api: api.clone() }),
            Duration::from_secs(3600),
        );
        let outbox = Outbox::with_sources(Service::Content, clock.clone(), ids.clone());
        let now = clock.now();
        let file = |kind: &'static str, format: &'static str, name: String, seed: u8| {
            (
                Uuid::now_v7(),
                kind,
                format,
                name,
                format!("{seed:02x}").repeat(32),
            )
        };
        let mut files = vec![file("pdf", "pdf", "AI Test 1.pdf".to_owned(), 1)];
        for part in 1..=4u8 {
            files.push(file(
                "audio",
                "mp3",
                format!("t1_audio{part}.mp3"),
                10 + part,
            ));
        }
        for (id, kind, format, name, sha) in &files {
            sqlx::query(
                "INSERT INTO files (id, owner_id, kind, format, original_name, size_bytes, sha256, \
                 storage_key, created_at) VALUES ($1, $2, $3, $4, $5, 1000, $6, $7, $8)",
            )
            .bind(id)
            .bind(user)
            .bind(kind)
            .bind(format)
            .bind(name)
            .bind(sha)
            .bind(format!("uploads/{user}/{id}"))
            .bind(now)
            .execute(&pool)
            .await
            .unwrap();
        }
        for (index, (id, ..)) in files.iter().enumerate().skip(1) {
            let part = u8::try_from(index).unwrap();
            let marker = if corrupt == Some(part) {
                vec![part, 0xff]
            } else {
                vec![part, 0]
            };
            store.insert(&format!("uploads/{user}/{id}"), marker);
        }
        let file_ids: Vec<Uuid> = files.iter().map(|f| f.0).collect();
        let env = || ImportEnv {
            ctx: Ctx {
                now,
                ids: ids.as_ref(),
            },
            outbox: &outbox,
        };
        let mut tx = pool.begin().await.unwrap();
        let import = create_import(
            &mut tx,
            env(),
            user,
            &NewImport {
                kind: ImportKind::Test,
                file_ids: file_ids.clone(),
                youtube_url: None,
                youtube_part: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let map: Vec<MapEntry> = file_ids
            .iter()
            .skip(1)
            .zip(1..)
            .map(|(file_id, part)| MapEntry {
                file_id: *file_id,
                test: 1,
                part,
            })
            .collect();
        let mut tx = pool.begin().await.unwrap();
        set_audio_map(&mut tx, env(), user, import, &map)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        for page in 1..=PAGES {
            let prefix = format!("imports/{user}/{import}/{}/", file_ids[0]);
            store.insert(
                &format!("{prefix}p{page:03}.jpg"),
                vec![0xff, 0xd8, 0xff, 1],
            );
            if page == QR_PAGE {
                store.insert(
                    &format!("{prefix}p{page:03}c.png"),
                    b"\x89PNG\r\n\x1a\n".to_vec(),
                );
            }
        }
        Self {
            api,
            content: pool,
            _content_db: content_db,
            driver,
            worker,
            user,
            import,
            seen: std::sync::Mutex::new(BTreeSet::new()),
        }
    }

    /// Hands the end events of ai-media to the content consumer, once each.
    async fn deliver_events(&self) -> bool {
        let mut moved = false;
        for subject in ["ai-media.job.completed.v1", "ai-media.job.failed.v1"] {
            for payload in self.api.events(subject).await {
                let job = Uuid::parse_str(payload["job_id"].as_str().unwrap()).unwrap();
                if !self.seen.lock().unwrap().insert((subject.to_owned(), job)) {
                    continue;
                }
                let delivery = Delivery {
                    subject: subject.to_owned(),
                    headers: vec![
                        ("Event-Id".to_owned(), Uuid::now_v7().to_string()),
                        ("Occurred-At".to_owned(), "2027-01-15T08:00:00Z".to_owned()),
                        ("Trace-Id".to_owned(), "t".to_owned()),
                        ("Schema-Version".to_owned(), "1".to_owned()),
                    ],
                    payload: serde_json::to_vec(&payload).unwrap(),
                    delivery_count: 1,
                };
                handle_delivery(
                    &self.content,
                    CONSUMER,
                    &delivery,
                    &JobEvents,
                    &EventContext::default(),
                )
                .await
                .unwrap();
                moved = true;
            }
        }
        moved
    }

    async fn run(&self) {
        let mut idle = 0;
        for _ in 0..200 {
            self.driver.drive_once().await.unwrap();
            let ran = self.api.drain(&self.worker).await;
            let moved = self.deliver_events().await;
            if ran > 0 || moved {
                idle = 0;
            } else {
                idle += 1;
                if idle >= 3 {
                    return;
                }
            }
        }
        panic!("the flow never settled");
    }

    async fn view(&self) -> content::store::imports::ImportView {
        let mut conn = self.content.acquire().await.unwrap();
        content::store::imports::get_import(&mut conn, self.user, self.import)
            .await
            .unwrap()
    }
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn t1_42_whole_flow_reaches_preview() {
    let both = Both::new(None).await;
    both.run().await;
    let view = both.view().await;
    assert_eq!(view.state, "preview", "{:?}", view.steps);
    assert_eq!(view.listening.map(|(questions, _)| questions), Some(40));
    let pool = &both.content;
    assert_eq!(
        count(pool, "SELECT count(DISTINCT part) FROM questions").await,
        4
    );
    assert_eq!(count(pool, "SELECT count(*) FROM section_audio").await, 4);
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM answers WHERE source = 'original'"
        )
        .await,
        40
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM question_evidence").await,
        40
    );
    let untimed = count(
        pool,
        "SELECT count(*) FROM question_evidence WHERE start_ms IS NULL",
    )
    .await;
    assert_eq!(untimed, 0, "every question has evidence with times");
    for step in &view.steps {
        assert!(
            step.parts
                .as_ref()
                .is_none_or(|parts| parts.iter().all(|p| p.done))
        );
    }
    let flagged = count(
        pool,
        "SELECT count(*) FROM questions WHERE 'NEEDS_CHECK_OCR' = ANY(flags)",
    )
    .await;
    assert!(flagged >= 1, "answers with variants wait for approval");
    assert_eq!(
        both.api
            .db
            .count("SELECT count(*) FROM jobs WHERE state = 'failed'")
            .await,
        0
    );
    let user_jobs = both
        .api
        .db
        .count("SELECT count(*) FROM jobs WHERE user_id IS NULL")
        .await;
    assert_eq!(user_jobs, 0);
    let _ = both.user;
}

#[tokio::test]
async fn t1_42_one_corrupt_audio_part_leaves_three_in_the_draft() {
    let both = Both::new(Some(3)).await;
    both.run().await;
    let view = both.view().await;
    assert_eq!(view.state, "preview", "{:?}", view.steps);
    for name in ["transcribed", "aligned"] {
        let step = view.steps.iter().find(|s| s.step.as_str() == name).unwrap();
        assert_eq!(step.warnings, 1, "{name}");
        let parts = step.parts.as_ref().unwrap();
        let bad: Vec<_> = parts.iter().filter(|p| !p.done).collect();
        assert_eq!(bad.len(), 1);
        assert_eq!(
            (bad[0].part, bad[0].code.as_deref()),
            (3, Some("STT_FAILED"))
        );
    }
    let pool = &both.content;
    let parts: Vec<i32> = sqlx::query_scalar("SELECT part FROM section_audio ORDER BY part")
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(parts, [1, 2, 4]);
    let timed: Vec<i32> = sqlx::query_scalar(
        "SELECT DISTINCT t.part FROM transcripts t JOIN transcript_sentences s \
         ON s.transcript_id = t.id WHERE s.start_ms IS NOT NULL ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(timed, [1, 2, 4]);
    assert_eq!(count(pool, "SELECT count(*) FROM questions").await, 40);
    assert_eq!(view.listening.map(|(questions, _)| questions), Some(40));
}
