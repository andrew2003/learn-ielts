//! Helpers for the tests of the file lane: the sandbox image, a store, a scanner, and a way to
//! run one job to its end.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ai_media::adapters::object_store::MemoryStore;
use ai_media::handlers::page_split::{self, PageSplitHandler, PageSplitSettings};
use ai_media::sandbox::FileSandbox;
use ai_media::sandbox::docker::{DockerSandbox, DockerSettings};
use ai_media::scan::{BuiltinScanner, Scanner};
use ai_media::worker::Registry;
use serde_json::{Value, json};
use uuid::Uuid;

use super::Api;

pub const IMAGE: &str = "learn-ielts/file-sandbox:1";
static BUILT: OnceLock<()> = OnceLock::new();

fn sandbox_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sandbox")
}

/// Builds the sandbox image (a no-op when nothing changed). Docker not being there is a failure, not a skip.
pub fn ensure_image() {
    BUILT.get_or_init(|| {
        let docker = Command::new("docker").arg("version").output();
        assert!(
            docker.is_ok_and(|out| out.status.success()),
            "Docker is required for these tests"
        );
        let built = Command::new("docker")
            .args(["build", "-t", IMAGE])
            .arg(sandbox_dir())
            .output()
            .unwrap_or_else(|error| panic!("docker build cannot start: {error}"));
        assert!(
            built.status.success(),
            "docker build failed: {}",
            String::from_utf8_lossy(&built.stderr)
        );
    });
}

pub fn docker_settings(docker: &str, tmp_base: PathBuf) -> DockerSettings {
    DockerSettings {
        docker: docker.to_owned(),
        image: IMAGE.to_owned(),
        tmp_base,
        parallel: 1,
    }
}

/// A real sandbox. Job folders go to the system temp folder.
pub fn docker_sandbox() -> Arc<DockerSandbox> {
    ensure_image();
    Arc::new(DockerSandbox::new(docker_settings(
        "docker",
        std::env::temp_dir(),
    )))
}

pub fn split_settings() -> PageSplitSettings {
    PageSplitSettings {
        max_pdf_bytes: 200 * 1_048_576,
        max_pages: 600,
        max_page_points: 2000,
        memory_mb: 1024,
        cpus: 2.0,
        pids: 128,
        max_output_bytes: 1024 * 1_048_576,
        job_timeout: Duration::from_secs(120),
    }
}

pub fn split_registry(
    store: Arc<MemoryStore>,
    scanner: Arc<dyn Scanner>,
    sandbox: Arc<dyn FileSandbox>,
    settings: PageSplitSettings,
) -> Registry {
    Registry::new().with(
        page_split::KIND,
        Arc::new(PageSplitHandler::new(store, scanner, sandbox, settings)),
    )
}

pub fn builtin_scanner() -> Arc<dyn Scanner> {
    Arc::new(BuiltinScanner::new())
}

/// The keys a page-reading kind reads for these page images: the text layer first, then the image.
pub fn with_text_layers(images: &[String]) -> Vec<String> {
    images
        .iter()
        .flat_map(|key| {
            ai_media::domain::page_input::text_key_of(key)
                .into_iter()
                .chain(std::iter::once(key.clone()))
        })
        .collect()
}

pub fn upload_key(user: Uuid, upload: Uuid) -> String {
    format!("uploads/{user}/{upload}")
}

/// Puts a file where `content` would, and returns its key.
pub fn put_upload(store: &MemoryStore, user: Uuid, bytes: Vec<u8>) -> String {
    let key = upload_key(user, Uuid::now_v7());
    store.insert(&key, bytes);
    key
}

pub fn split_input(import: Uuid, file: Uuid, key: &str) -> Value {
    json!({"import_id": import, "file_id": file, "source_key": key})
}

/// Creates a job of `kind` for `user` with this input and returns its id.
pub async fn submit(api: &Api, kind: &str, user: Option<Uuid>, input: Value) -> Uuid {
    let mut body = json!({
        "kind": kind,
        "priority": "now",
        "resource": {"type": "import", "id": Uuid::now_v7()},
        "input": input,
    });
    if let Some(user) = user {
        body["user_id"] = json!(user);
    }
    let reply = api.create("content", &body).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    Uuid::parse_str(reply.json()["job_id"].as_str().unwrap_or_default()).unwrap()
}

/// Runs the job with a worker of `registry` until nothing is left to run now.
pub async fn run_all(api: &Api, registry: Registry) -> usize {
    let worker = api.worker(registry);
    api.drain(&worker).await
}

/// The result of a succeeded job as the creating service reads it.
pub async fn result_of(api: &Api, id: Uuid) -> Value {
    let reply = api.result("content", id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// Everything a handler may have put into the database for this job, as text, for "never leaks"
/// checks: the result, the job row and the events.
pub async fn everything_stored(api: &Api) -> String {
    let mut text = String::new();
    for sql in [
        "SELECT output::text FROM job_results",
        "SELECT meta::text FROM job_results",
        "SELECT warnings::text FROM job_results",
        "SELECT payload::text FROM outbox_events",
        "SELECT coalesce(code, '') || coalesce(step, '') FROM jobs",
    ] {
        let rows: Vec<Option<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_all(&api.db.pool)
            .await
            .unwrap_or_default();
        for row in rows.into_iter().flatten() {
            text.push_str(&row);
        }
    }
    text
}

/// Labelled containers whose name starts with `lis-<job>`.
pub fn containers_of(job: Uuid) -> usize {
    let out = Command::new("docker")
        .args([
            "ps",
            "-aq",
            "--filter",
            "label=learn-ielts.sandbox=1",
            "--filter",
            &format!("name=lis-{job}"),
        ])
        .output()
        .map(|out| out.stdout)
        .unwrap_or_default();
    String::from_utf8_lossy(&out).split_whitespace().count()
}

/// Job folders of this job left in the system temp folder.
pub fn folders_of(job: &str) -> usize {
    std::fs::read_dir(std::env::temp_dir())
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(&format!("lis-{job}"))
                })
                .count()
        })
        .unwrap_or(0)
}

/// Everything the service logs while this guard lives, on the current thread.
#[derive(Clone, Default)]
pub struct LogBuffer(Arc<std::sync::Mutex<Vec<u8>>>);

impl LogBuffer {
    pub fn text(&self) -> String {
        let bytes = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Starts capturing logs (all levels). Keep the guard until the end of the test, and run the test
/// on the current-thread runtime so the worker's tasks log on this thread.
pub fn capture_logs() -> (LogBuffer, tracing::subscriber::DefaultGuard) {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    (buffer, tracing::subscriber::set_default(subscriber))
}
