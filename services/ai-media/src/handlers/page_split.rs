//! `import.page_split`: a PDF or a photo (PNG, JPEG, WebP) from the file store becomes page
//! images, made inside the sandbox. A photo is one page, turned upright when the tool can tell.
//!
//! Order: check the input and the key prefix, read the object with a size limit, look at the
//! first bytes, scan for viruses, run the tool in the sandbox, check everything it wrote, upload
//! the images and the text layers (`pNNN.txt`, only for pages that have one). No page text, no QR
//! payload and no file name goes into the output or a log.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::JobMonitor;
use crate::adapters::llm::MAX_IMAGE_BYTES;
use crate::adapters::object_store::{KeyRules, ObjectStore};
use crate::config::TOOL_DEADLINE_MARGIN_SECS;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobMeta, JobOutput, Warning};
use crate::domain::pages::{
    NumberSource, PageNumber, choose_printed, infer_between_neighbours, unreadable_between_numbers,
};
use crate::sandbox::{FileSandbox, InputFile, SandboxJob, SandboxLimits};
use crate::scan::{ScanState, Scanner};
use crate::worker::{JobContext, JobHandler};

pub const KIND: &str = "import.page_split";
pub const SCHEMA: &str = "page_split@1";
pub const PROVIDER: &str = "sandbox";
pub const MODEL: &str = "file-sandbox:1";
const ACCOUNT: &str = "local";
const TOOL: &str = "/opt/file-tool/file_tool.py";
const DPI: u32 = 150;
const UPLOAD_PARALLEL: usize = 4;
const MAX_RESULT_BYTES: u64 = 1 << 20;
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_BOXES: usize = 50;
const MAX_TOKENS: usize = 20;
const PROGRESS_DOWNLOADED: u8 = 10;
const PROGRESS_SCANNED: u8 = 20;
const PROGRESS_UPLOADED: u8 = 95;
const JPEG_MAGIC: &[u8] = &[0xff, 0xd8, 0xff];
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
const PDF_MAGIC: &[u8] = b"%PDF-";
/// The largest photo content accepts.
const MAX_PHOTO_BYTES: u64 = 20 * 1_048_576;
const MAX_TEXT_FILE_BYTES: u64 = 100 * 1024;

#[derive(Debug, Clone)]
pub struct PageSplitSettings {
    pub max_pdf_bytes: u64,
    pub max_pages: u32,
    pub max_page_points: u32,
    pub memory_mb: u64,
    pub cpus: f64,
    pub pids: u64,
    pub max_output_bytes: u64,
    pub job_timeout: Duration,
}

pub struct PageSplitHandler {
    store: Arc<dyn ObjectStore>,
    scanner: Arc<dyn Scanner>,
    sandbox: Arc<dyn FileSandbox>,
    settings: PageSplitSettings,
}

#[derive(Deserialize)]
struct Input {
    import_id: Uuid,
    file_id: Uuid,
    source_key: String,
}

#[derive(Deserialize)]
struct ToolBox {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

#[derive(Deserialize)]
struct ToolPage {
    n: u32,
    rotation: u32,
    has_text: bool,
    bottom: Vec<String>,
    top: Vec<String>,
    qr: Vec<ToolBox>,
    clean: bool,
    /// Only a photo can be unsure about its turn; the tool leaves it out for a PDF.
    #[serde(default)]
    rotation_unsure: bool,
}

#[derive(Deserialize)]
struct ToolResult {
    pages_total: u32,
    pages: Vec<ToolPage>,
}

/// What the first bytes of the file say it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pdf,
    Photo,
}

fn kind_of(bytes: &[u8]) -> Option<Kind> {
    if bytes.starts_with(PDF_MAGIC) {
        Some(Kind::Pdf)
    } else if bytes.starts_with(PNG_MAGIC)
        || bytes.starts_with(JPEG_MAGIC)
        || (bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP")
    {
        Some(Kind::Photo)
    } else {
        None
    }
}

/// The key of the text layer of a page: `p001.txt` next to `p001.jpg`.
pub fn text_key(rules: &KeyRules, import: Uuid, file: Uuid, page: u32) -> String {
    format!("{}{file}/p{page:03}.txt", rules.import_prefix(import))
}

/// The key of a page image: the original (`p001.jpg`) or its copy with the QR boxes painted
/// white (`p001c.png`).
pub fn page_key(rules: &KeyRules, import: Uuid, file: Uuid, page: u32, clean: bool) -> String {
    let prefix = rules.import_prefix(import);
    if clean {
        format!("{prefix}{file}/p{page:03}c.png")
    } else {
        format!("{prefix}{file}/p{page:03}.jpg")
    }
}

fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn internal() -> JobError {
    JobError::retryable(JobCode::Internal)
}

fn digits_only(token: &str) -> bool {
    !token.is_empty() && token.len() <= 4 && token.bytes().all(|b| b.is_ascii_digit())
}

/// Every number the tool wrote is range-checked: the host trusts nothing it reads back.
fn validate(result: &ToolResult, max_pages: u32) -> Result<(), JobError> {
    let total = usize::try_from(result.pages_total).map_err(|_| internal())?;
    if result.pages_total == 0 || result.pages_total > max_pages || result.pages.len() != total {
        return Err(internal());
    }
    for (index, page) in result.pages.iter().enumerate() {
        let expected = u32::try_from(index + 1).map_err(|_| internal())?;
        let box_ok = |b: &ToolBox| {
            (0..=1000).contains(&b.x)
                && (0..=1000).contains(&b.y)
                && b.w >= 1
                && b.h >= 1
                && b.x + b.w <= 1000
                && b.y + b.h <= 1000
        };
        let fine = page.n == expected
            && matches!(page.rotation, 0 | 90 | 180 | 270)
            && page.bottom.len() <= MAX_TOKENS
            && page.top.len() <= MAX_TOKENS
            && page.bottom.iter().chain(&page.top).all(|t| digits_only(t))
            && page.qr.len() <= MAX_BOXES
            && page.qr.iter().all(box_ok)
            && page.clean == !page.qr.is_empty();
        if !fine {
            return Err(internal());
        }
    }
    Ok(())
}

fn exit_error(exit_code: i32) -> JobError {
    match exit_code {
        10 => JobError::permanent(JobCode::FileCorrupt),
        11 => JobError::permanent(JobCode::InputTooLarge),
        12 => JobError::retryable(JobCode::FileTimeout),
        13 => JobError::permanent(JobCode::ImageUnreadable),
        _ => internal(),
    }
}

struct Upload {
    key: String,
    path: std::path::PathBuf,
    content_type: &'static str,
}

impl PageSplitHandler {
    pub fn new(
        store: Arc<dyn ObjectStore>,
        scanner: Arc<dyn Scanner>,
        sandbox: Arc<dyn FileSandbox>,
        settings: PageSplitSettings,
    ) -> Self {
        Self {
            store,
            scanner,
            sandbox,
            settings,
        }
    }

    fn command(&self, kind: Kind) -> Vec<String> {
        let deadline = self
            .settings
            .job_timeout
            .as_secs()
            .saturating_sub(TOOL_DEADLINE_MARGIN_SECS)
            .max(1);
        let parts: Vec<String> = match kind {
            Kind::Pdf => [
                "python3",
                TOOL,
                "split",
                "--pdf",
                "/in/source.pdf",
                "--out",
                "/out",
                "--dpi",
                &DPI.to_string(),
                "--max-pages",
                &self.settings.max_pages.to_string(),
                "--max-page-points",
                &self.settings.max_page_points.to_string(),
                "--max-image-bytes",
                &MAX_IMAGE_BYTES.to_string(),
                "--deadline-secs",
                &deadline.to_string(),
            ]
            .iter()
            .map(|part| (*part).to_owned())
            .collect(),
            Kind::Photo => [
                "python3",
                TOOL,
                "image",
                "--image",
                "/in/source.img",
                "--out",
                "/out",
                "--max-image-bytes",
                &MAX_IMAGE_BYTES.to_string(),
                "--deadline-secs",
                &deadline.to_string(),
            ]
            .iter()
            .map(|part| (*part).to_owned())
            .collect(),
        };
        parts
    }

    fn limits(&self) -> SandboxLimits {
        SandboxLimits {
            memory_mb: self.settings.memory_mb,
            cpus: self.settings.cpus,
            pids: self.settings.pids,
            max_output_bytes: self.settings.max_output_bytes,
            max_file_bytes: MAX_FILE_BYTES.min(self.settings.max_output_bytes),
            deadline: self.settings.job_timeout,
        }
    }

    async fn read_source(&self, key: &str) -> Result<(Vec<u8>, Kind), JobError> {
        let size = self.store.head(key).await.map_err(|e| e.job_error())?;
        if size == 0 {
            return Err(JobError::permanent(JobCode::FileCorrupt));
        }
        if size > self.settings.max_pdf_bytes {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        let bytes = self
            .store
            .get(key, self.settings.max_pdf_bytes)
            .await
            .map_err(|e| e.job_error())?;
        let kind = kind_of(&bytes).ok_or_else(|| JobError::permanent(JobCode::FileCorrupt))?;
        if kind == Kind::Photo && u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_PHOTO_BYTES {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        Ok((bytes, kind))
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if !rules.may_read_upload(&input.source_key) {
            return Err(invalid());
        }
        context.set_step("download").await;
        let (bytes, kind) = self.read_source(&input.source_key).await?;
        context.report_progress(PROGRESS_DOWNLOADED).await;

        context.set_step("scan").await;
        let verdict = self.scanner.scan(&bytes).await?;
        if verdict.state == ScanState::Infected {
            tracing::warn!(job_id = %context.id, "the file was found infected");
            return Err(JobError::permanent(JobCode::FileInfected));
        }
        context.report_progress(PROGRESS_SCANNED).await;

        context.set_step("split").await;
        let finished = self
            .sandbox
            .run(SandboxJob {
                label: format!("{}-{}", context.id, context.attempt),
                command: self.command(kind),
                inputs: vec![InputFile {
                    name: match kind {
                        Kind::Pdf => "source.pdf",
                        Kind::Photo => "source.img",
                    }
                    .to_owned(),
                    bytes,
                }],
                limits: self.limits(),
                monitor: Arc::new(JobMonitor::new(context.clone())),
            })
            .await
            .map_err(|error| error.job_error())?;
        if finished.exit_code != 0 {
            return Err(exit_error(finished.exit_code));
        }
        let out_dir = finished.work.out_dir();
        let result = read_result(&out_dir).await?;
        validate(&result, self.settings.max_pages)?;

        let mut uploads = Vec::new();
        for page in &result.pages {
            uploads.push(upload_of(&rules, &input, &out_dir, page.n, false));
            if page.clean {
                uploads.push(upload_of(&rules, &input, &out_dir, page.n, true));
            }
        }
        check_images(&uploads).await?;
        for page in result.pages.iter().filter(|page| page.has_text) {
            if let Some(upload) = text_upload_of(&rules, &input, &out_dir, page.n).await? {
                uploads.push(upload);
            }
        }
        if context.is_cancelled().await {
            return Err(JobError::permanent(JobCode::Cancelled));
        }
        context.set_step("upload").await;
        self.upload(uploads).await?;
        context.report_progress(PROGRESS_UPLOADED).await;
        tracing::info!(job_id = %context.id, pages = result.pages_total, "the file was split");
        Ok(output_of(&result, verdict, context.attempt))
    }

    async fn upload(&self, uploads: Vec<Upload>) -> Result<(), JobError> {
        let store = self.store.clone();
        let mut results = stream::iter(uploads)
            .map(|upload| {
                let store = store.clone();
                async move {
                    let bytes = tokio::fs::read(&upload.path)
                        .await
                        .map_err(|_| internal())?;
                    store
                        .put(&upload.key, bytes, upload.content_type)
                        .await
                        .map_err(|e| e.job_error())
                }
            })
            .buffer_unordered(UPLOAD_PARALLEL);
        while let Some(result) = results.next().await {
            result?;
        }
        Ok(())
    }
}

fn upload_of(rules: &KeyRules, input: &Input, out_dir: &Path, page: u32, clean: bool) -> Upload {
    let name = if clean {
        format!("p{page:03}c.png")
    } else {
        format!("p{page:03}.jpg")
    };
    Upload {
        key: page_key(rules, input.import_id, input.file_id, page, clean),
        path: out_dir.join(name),
        content_type: if clean { "image/png" } else { "image/jpeg" },
    }
}

/// The text layer of a page, when the tool wrote one: a plain file of at most 100 KiB that is
/// valid UTF-8. A page with no such file is read from its image.
async fn text_upload_of(
    rules: &KeyRules,
    input: &Input,
    out_dir: &Path,
    page: u32,
) -> Result<Option<Upload>, JobError> {
    let path = out_dir.join(format!("p{page:03}.txt"));
    let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() > MAX_TEXT_FILE_BYTES {
        return Err(internal());
    }
    let bytes = tokio::fs::read(&path).await.map_err(|_| internal())?;
    if std::str::from_utf8(&bytes).is_err() {
        return Err(internal());
    }
    Ok(Some(Upload {
        key: text_key(rules, input.import_id, input.file_id, page),
        path,
        content_type: "text/plain; charset=utf-8",
    }))
}

async fn read_result(out_dir: &Path) -> Result<ToolResult, JobError> {
    let path = out_dir.join("result.json");
    let meta = tokio::fs::symlink_metadata(&path)
        .await
        .map_err(|_| internal())?;
    if !meta.is_file() || meta.len() > MAX_RESULT_BYTES {
        return Err(internal());
    }
    let bytes = tokio::fs::read(&path).await.map_err(|_| internal())?;
    serde_json::from_slice(&bytes).map_err(|_| internal())
}

/// Every image must exist as a plain file, start like its type, and fit the limit of a model
/// call. Nothing is uploaded when one does not.
async fn check_images(uploads: &[Upload]) -> Result<(), JobError> {
    for upload in uploads {
        let meta = tokio::fs::symlink_metadata(&upload.path)
            .await
            .map_err(|_| internal())?;
        if !meta.is_file() {
            return Err(internal());
        }
        if meta.len() > u64::try_from(MAX_IMAGE_BYTES).unwrap_or(u64::MAX) {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        let magic = if upload.content_type == "image/png" {
            PNG_MAGIC
        } else {
            JPEG_MAGIC
        };
        let mut head = vec![0u8; magic.len()];
        let mut file = tokio::fs::File::open(&upload.path)
            .await
            .map_err(|_| internal())?;
        tokio::io::AsyncReadExt::read_exact(&mut file, &mut head)
            .await
            .map_err(|_| internal())?;
        if head != magic {
            return Err(internal());
        }
    }
    Ok(())
}

fn output_of(result: &ToolResult, verdict: crate::scan::ScanVerdict, attempt: u32) -> JobOutput {
    let mut numbers: Vec<PageNumber> = result
        .pages
        .iter()
        .map(|page| {
            let printed = choose_printed(&page.bottom, &page.top);
            PageNumber {
                pdf_page: page.n,
                printed,
                source: if printed.is_some() {
                    NumberSource::Read
                } else {
                    NumberSource::None
                },
            }
        })
        .collect();
    infer_between_neighbours(&mut numbers);
    let warnings = unreadable_between_numbers(&numbers)
        .into_iter()
        .map(|index| Warning {
            path: format!("pages[{index}].printed"),
            code: "NUMBER_UNREADABLE".to_owned(),
        })
        .collect();
    let pages: Vec<Value> = result
        .pages
        .iter()
        .zip(&numbers)
        .map(|(page, number)| {
            json!({
                "n": page.n,
                "printed": number.printed.map(|printed| printed.to_string()),
                "number_source": number.source,
                "rotation": page.rotation,
                "has_text": page.has_text,
                "rotation_unsure": page.rotation_unsure,
                "qr": page.qr.iter().map(|b| json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h})).collect::<Vec<_>>(),
                "clean": page.clean,
            })
        })
        .collect();
    JobOutput {
        schema: SCHEMA.to_owned(),
        meta: JobMeta::new(PROVIDER, MODEL, None, ACCOUNT, attempt),
        output: Some(json!({
            "pages_total": result.pages_total,
            "scan": {"state": verdict.state.as_str(), "engine": verdict.engine.as_str()},
            "pages": pages,
        })),
        warnings,
    }
}

impl JobHandler for PageSplitHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(n: u32) -> ToolPage {
        ToolPage {
            n,
            rotation: 0,
            has_text: true,
            bottom: vec!["10".to_owned()],
            top: vec![],
            qr: vec![],
            clean: false,
            rotation_unsure: false,
        }
    }

    fn result(pages: Vec<ToolPage>) -> ToolResult {
        ToolResult {
            pages_total: u32::try_from(pages.len()).unwrap_or(0),
            pages,
        }
    }

    #[test]
    fn f01_r09_a_sane_result_passes() {
        assert!(validate(&result(vec![page(1), page(2)]), 600).is_ok());
    }

    #[test]
    fn f01_r09_a_result_with_out_of_range_numbers_is_refused() {
        let mut bad_rotation = page(1);
        bad_rotation.rotation = 45;
        let mut bad_token = page(1);
        bad_token.bottom = vec!["12345".to_owned()];
        let mut bad_box = page(1);
        bad_box.qr = vec![ToolBox {
            x: 900,
            y: 0,
            w: 200,
            h: 10,
        }];
        bad_box.clean = true;
        let mut clean_without_box = page(1);
        clean_without_box.clean = true;
        for pages in [
            vec![bad_rotation],
            vec![bad_token],
            vec![bad_box],
            vec![clean_without_box],
            vec![page(2)],
            vec![],
        ] {
            assert!(validate(&result(pages), 600).is_err());
        }
        assert!(validate(&result(vec![page(1), page(2)]), 1).is_err());
    }

    #[test]
    fn f01_r09_tool_exit_codes_map_to_job_codes() {
        assert_eq!(exit_error(10).code, JobCode::FileCorrupt);
        assert!(!exit_error(10).retryable);
        assert_eq!(exit_error(11).code, JobCode::InputTooLarge);
        assert_eq!(exit_error(12).code, JobCode::FileTimeout);
        assert!(exit_error(12).retryable);
        assert_eq!(exit_error(1).code, JobCode::Internal);
    }

    #[test]
    fn f01_r02_photo_signatures_are_told_by_their_first_bytes() {
        assert_eq!(kind_of(b"%PDF-1.7"), Some(Kind::Pdf));
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\nrest"), Some(Kind::Photo));
        assert_eq!(kind_of(&[0xff, 0xd8, 0xff, 0xe0, 0]), Some(Kind::Photo));
        assert_eq!(kind_of(b"RIFF\x10\0\0\0WEBPVP8 "), Some(Kind::Photo));
        assert_eq!(kind_of(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(kind_of(b"GIF89a"), None);
        assert_eq!(kind_of(b""), None);
    }

    #[test]
    fn f01_r02_tool_exit_thirteen_is_an_unreadable_image() {
        assert_eq!(exit_error(13).code, JobCode::ImageUnreadable);
        assert!(!exit_error(13).retryable);
    }

    #[test]
    fn f01_r25_text_key_sits_next_to_the_page_image() {
        let rules = KeyRules {
            user: Uuid::now_v7(),
        };
        let (import, file) = (Uuid::now_v7(), Uuid::now_v7());
        assert_eq!(
            text_key(&rules, import, file, 3),
            page_key(&rules, import, file, 3, false).replace(".jpg", ".txt")
        );
    }

    #[test]
    fn f01_r16_page_keys_are_fixed_by_the_ids() {
        let rules = KeyRules {
            user: Uuid::now_v7(),
        };
        let (import, file) = (Uuid::now_v7(), Uuid::now_v7());
        assert_eq!(
            page_key(&rules, import, file, 3, false),
            format!("imports/{}/{import}/{file}/p003.jpg", rules.user)
        );
        assert!(page_key(&rules, import, file, 1234, true).ends_with("/p1234c.png"));
    }
}
