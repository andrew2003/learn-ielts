//! The two lanes of workers. The file lane runs `import.page_split` and nothing else; it holds
//! no model client and no key, and the files it opens never leave the sandbox. The general lane
//! runs every other kind. A long file job can therefore never keep an AI job waiting.

use std::sync::Arc;
use std::time::Duration;

use common::auth::InternalKey;
use common::events::Clock;

use crate::adapters::material::{ClassifyMaterial, HttpMaterial, MaterialSource};
use crate::adapters::object_store::ObjectStore;
use crate::adapters::{AdapterError, AdapterSet};
use crate::config::{Config, FileConfig};
use crate::handlers::align::{self, AlignHandler};
use crate::handlers::answer_suggest::{self, AnswerSuggestHandler};
use crate::handlers::autofill::{self, AutofillHandler};
use crate::handlers::classify::{self, ClassifyHandler};
use crate::handlers::collocations::{self, CollocationsHandler};
use crate::handlers::compose::{self, ComposeHandler};
use crate::handlers::detect_tests::{self, DetectTestsHandler};
use crate::handlers::grammar_exercises::{self, GrammarExercisesHandler};
use crate::handlers::grammar_feedback::{self, GrammarFeedbackHandler};
use crate::handlers::page_roles::{self, PageRolesHandler};
use crate::handlers::page_split::{self, PageSplitHandler, PageSplitSettings};
use crate::handlers::recognize::{self, RecognizeHandler};
use crate::handlers::sentence_check::{self, SentenceCheckHandler};
use crate::handlers::stt_words::{self, SttWordsHandler};
use crate::handlers::transcript::{self, TranscriptHandler};
use crate::handlers::translate::{self, TranslateHandler};
use crate::handlers::trap_mark::{self, TrapMarkHandler};
use crate::handlers::tts::{self, TtsHandler};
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

/// The client of `content`'s draft material, when `CONTENT_URL` is set.
pub fn material_source(
    config: &Config,
    key: InternalKey,
    clock: Arc<dyn Clock>,
) -> Result<Option<Arc<dyn MaterialSource>>, AdapterError> {
    match &config.content_url {
        None => Ok(None),
        Some(url) => {
            let source: Arc<dyn MaterialSource> = Arc::new(HttpMaterial::new(url, key, clock)?);
            Ok(Some(source))
        }
    }
}

/// The client of `content`'s completed tests, when `CONTENT_URL` is set.
pub fn classify_source(
    config: &Config,
    key: InternalKey,
    clock: Arc<dyn Clock>,
) -> Result<Option<Arc<dyn ClassifyMaterial>>, AdapterError> {
    match &config.content_url {
        None => Ok(None),
        Some(url) => {
            let source: Arc<dyn ClassifyMaterial> = Arc::new(HttpMaterial::new(url, key, clock)?);
            Ok(Some(source))
        }
    }
}

/// Adds `import.classify` to the general lane when its source exists. Without `CONTENT_URL` the
/// kind has no handler and its jobs wait in the queue.
pub fn add_classify(
    lanes: &mut Lanes,
    source: Option<Arc<dyn ClassifyMaterial>>,
    adapters: Arc<AdapterSet>,
) {
    match source {
        Some(source) => {
            lanes.general = std::mem::take(&mut lanes.general).with(
                classify::KIND,
                Arc::new(ClassifyHandler::new(source, adapters)),
            );
        }
        None => tracing::warn!("CONTENT_URL is not set: import.classify has no handler"),
    }
}

/// Builds the registries. A kind that reads the draft of an import runs when `material` is
/// given; the file and book kinds and the speech kind need a file store. Without what a kind
/// needs it has no handler and its jobs wait in the queue.
pub fn build(
    config: &Config,
    store: Option<Arc<dyn ObjectStore>>,
    adapters: Arc<AdapterSet>,
    sandbox: Arc<dyn FileSandbox>,
    material: Option<Arc<dyn MaterialSource>>,
) -> Lanes {
    let mut general = Registry::new()
        .with(
            translate::KIND,
            Arc::new(TranslateHandler::new(adapters.clone())),
        )
        .with(
            compose::KIND,
            Arc::new(ComposeHandler::new(adapters.clone())),
        )
        .with(
            autofill::KIND,
            Arc::new(AutofillHandler::new(adapters.clone())),
        )
        .with(
            collocations::KIND,
            Arc::new(CollocationsHandler::new(adapters.clone())),
        )
        .with(
            sentence_check::KIND,
            Arc::new(SentenceCheckHandler::new(adapters.clone())),
        )
        .with(
            grammar_exercises::KIND,
            Arc::new(GrammarExercisesHandler::new(adapters.clone())),
        )
        .with(
            grammar_feedback::KIND,
            Arc::new(GrammarFeedbackHandler::new(adapters.clone())),
        );
    match material {
        Some(source) => {
            general = general
                .with(
                    trap_mark::KIND,
                    Arc::new(TrapMarkHandler::new(source.clone(), adapters.clone())),
                )
                .with(
                    answer_suggest::KIND,
                    Arc::new(AnswerSuggestHandler::new(source, adapters.clone())),
                );
        }
        None => tracing::warn!(
            "CONTENT_URL is not set: import.trap_mark and import.answer_suggest have no handler"
        ),
    }
    let Some(store) = store else {
        tracing::warn!("S3_ENDPOINT is not set: the file and book kinds have no handler");
        return Lanes {
            file: None,
            general,
        };
    };
    let general = general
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
            Arc::new(TranscriptHandler::new(store.clone(), adapters.clone())),
        )
        .with(align::KIND, Arc::new(AlignHandler::new(store.clone())))
        .with(
            tts::KIND,
            Arc::new(TtsHandler::new(store.clone(), adapters)),
        );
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
