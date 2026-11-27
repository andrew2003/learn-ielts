//! The two lanes of workers. The file lane runs `import.page_split` and nothing else; it holds
//! no model client and no key, and the files it opens never leave the sandbox. The general lane
//! runs every other kind. A long file job can therefore never keep an AI job waiting.

use std::sync::Arc;
use std::time::Duration;

use crate::adapters::AdapterSet;
use crate::adapters::object_store::ObjectStore;
use crate::config::{Config, FileConfig};
use crate::handlers::align::{self, AlignHandler};
use crate::handlers::detect_tests::{self, DetectTestsHandler};
use crate::handlers::page_roles::{self, PageRolesHandler};
use crate::handlers::page_split::{self, PageSplitHandler, PageSplitSettings};
use crate::handlers::recognize::{self, RecognizeHandler};
use crate::handlers::stt_words::{self, SttWordsHandler};
use crate::handlers::transcript::{self, TranscriptHandler};
use crate::sandbox::FileSandbox;
use crate::scan::{BuiltinScanner, ClamdScanner, Scanner};
use crate::worker::{Registry, WorkerSettings};

/// The handlers of each lane. `file` is `None` when that lane must not start.
pub struct Lanes {
    pub file: Option<Registry>,
    pub general: Registry,
}

/// The scanner of the file lane: a clamd when one is named, else the built-in one; with
/// `SCAN_REQUIRED` and no clamd there is none and the lane does not start.
pub fn choose_scanner(file: &FileConfig) -> Option<Arc<dyn Scanner>> {
    match (&file.clamd_addr, file.scan_required) {
        (Some(address), _) => Some(Arc::new(ClamdScanner::new(address))),
        (None, false) => Some(Arc::new(BuiltinScanner::new())),
        (None, true) => None,
    }
}

fn split_settings(file: &FileConfig) -> PageSplitSettings {
    PageSplitSettings {
        max_pdf_bytes: file.max_pdf_mb * 1_048_576,
        max_pages: file.max_pages,
        max_page_points: file.max_page_points,
        memory_mb: file.memory_mb,
        cpus: file.cpus,
        pids: file.pids,
        max_output_bytes: file.max_output_mb * 1_048_576,
        job_timeout: file.job_timeout,
    }
}

/// Builds the registries. Without a file store neither lane has anything to read, so both stay
/// without their handlers and the jobs wait in the queue.
pub fn build(
    config: &Config,
    store: Option<Arc<dyn ObjectStore>>,
    adapters: Arc<AdapterSet>,
    sandbox: Arc<dyn FileSandbox>,
) -> Lanes {
    let Some(store) = store else {
        tracing::warn!("S3_ENDPOINT is not set: the file and book kinds have no handler");
        return Lanes {
            file: None,
            general: Registry::new(),
        };
    };
    let general = Registry::new()
        .with(
            detect_tests::KIND,
            Arc::new(DetectTestsHandler::new(store.clone(), adapters.clone())),
        )
        .with(
            page_roles::KIND,
            Arc::new(PageRolesHandler::new(store.clone(), adapters.clone())),
        )
        .with(
            stt_words::KIND,
            Arc::new(SttWordsHandler::new(
                store.clone(),
                adapters.clone(),
                config
                    .file
                    .tmp_dir
                    .clone()
                    .unwrap_or_else(std::env::temp_dir),
            )),
        )
        .with(
            recognize::KIND,
            Arc::new(RecognizeHandler::new(store.clone(), adapters.clone())),
        )
        .with(
            transcript::KIND,
            Arc::new(TranscriptHandler::new(store.clone(), adapters)),
        )
        .with(align::KIND, Arc::new(AlignHandler::new(store.clone())));
    let file = match choose_scanner(&config.file) {
        Some(scanner) => Some(Registry::new().with(
            page_split::KIND,
            Arc::new(PageSplitHandler::new(
                store,
                scanner,
                sandbox,
                split_settings(&config.file),
            )),
        )),
        None => {
            tracing::error!(
                "SCAN_REQUIRED is on and CLAMD_ADDR is not set: the file lane is not started"
            );
            None
        }
    };
    Lanes { file, general }
}

/// The general lane runs the speech job, which may last as long as the speech timeout, so its
/// lease must outlast that timeout.
pub fn general_worker_settings(config: &Config) -> WorkerSettings {
    let mut settings = config.worker_settings();
    settings.lease = config
        .lease
        .max(config.stt_timeout + Duration::from_secs(120));
    settings
}

/// A file job may run as long as its timeout, plus the time to upload, before its lease runs out.
pub fn file_worker_settings(config: &Config) -> WorkerSettings {
    let mut settings = config.worker_settings();
    settings.lease = config
        .lease
        .max(config.file.job_timeout + Duration::from_secs(120));
    settings
}
