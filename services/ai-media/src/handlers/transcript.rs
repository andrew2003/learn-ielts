//! `import.transcript`: the transcript pages of one Test are read one page per model call, and
//! the sentences are joined into parts with the evidence of each question. Only the pages the
//! caller lists are read, in the order listed, from the import's own folder.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use uuid::Uuid;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest, MAX_IMAGE_BYTES};
use crate::adapters::object_store::{KeyRules, ObjectStore};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{IssueEntry, JobMeta, JobOutput, NEEDS_CHECK, Warning};
use crate::domain::prompts::prompt_for;
use crate::domain::transcript_page::{PageRead, join_pages, page_shape, sentences_of};
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::transcript_page::{KIND, SCHEMA};
pub const MAX_PAGES: usize = 12;
const MAX_TOKENS: u32 = 8000;
pub const PAGE_SENTENCE: &str =
    "This image is one page of the transcript of one IELTS Listening test.";

pub struct TranscriptHandler {
    store: Arc<dyn ObjectStore>,
    adapters: Arc<AdapterSet>,
}

#[derive(Deserialize)]
struct PageRef {
    pdf_page: u32,
    image_key: String,
}

#[derive(Deserialize)]
struct Input {
    import_id: Uuid,
    pages: Vec<PageRef>,
}

fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn media_type(key: &str) -> Option<&'static str> {
    let lower = key.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if lower.ends_with(".png") {
        Some("image/png")
    } else {
        None
    }
}

impl TranscriptHandler {
    pub fn new(store: Arc<dyn ObjectStore>, adapters: Arc<AdapterSet>) -> Self {
        Self { store, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if input.pages.is_empty() || input.pages.len() > MAX_PAGES {
            return Err(invalid());
        }
        let mut numbers: Vec<u32> = Vec::new();
        let mut kinds = Vec::with_capacity(input.pages.len());
        for page in &input.pages {
            if page.pdf_page == 0 || numbers.contains(&page.pdf_page) {
                return Err(invalid());
            }
            numbers.push(page.pdf_page);
            if !rules.may_read_import(input.import_id, &page.image_key) {
                return Err(invalid());
            }
            kinds.push(media_type(&page.image_key).ok_or_else(invalid)?);
        }
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let shape = page_shape();
        let max_image = u64::try_from(MAX_IMAGE_BYTES).unwrap_or(u64::MAX);

        let mut meta = JobMeta::new(
            client.provider(),
            &profile.model,
            Some(profile.prompt_version),
            client.account(),
            context.attempt,
        );
        let mut reads: Vec<PageRead> = Vec::with_capacity(input.pages.len());
        let total = input.pages.len();
        for (index, (page, media)) in input.pages.iter().zip(kinds).enumerate() {
            context.set_step("read_page").await;
            let bytes = self
                .store
                .get(&page.image_key, max_image)
                .await
                .map_err(|e| e.job_error())?;
            let parts = vec![
                LlmPart::Text(PAGE_SENTENCE.to_owned()),
                LlmPart::Image {
                    media_type: media.to_owned(),
                    bytes,
                },
            ];
            let request = LlmRequest::new(&profile.model, &system, parts, MAX_TOKENS);
            let reply =
                call_structured(client.as_ref(), request, &shape, &profile, context.attempt)
                    .await?;
            meta.calls += reply.meta.calls;
            meta.input_tokens += reply.meta.input_tokens;
            meta.output_tokens += reply.meta.output_tokens;
            for issue in &reply.meta.issues {
                let path = if issue.path.is_empty() {
                    format!("pages[{index}]")
                } else {
                    format!("pages[{index}].{}", issue.path)
                };
                meta.issues.push(IssueEntry {
                    path,
                    code: issue.code,
                });
            }
            reads.push(PageRead {
                pdf_page: page.pdf_page,
                sentences: reply.output.as_ref().and_then(sentences_of),
            });
            let done =
                u64::try_from(index + 1).unwrap_or(0) * 85 / u64::try_from(total).unwrap_or(1);
            context
                .report_progress(u8::try_from(10 + done).unwrap_or(95))
                .await;
        }

        context.set_step("join").await;
        let all_failed = reads.iter().all(|read| read.sentences.is_none());
        let (output, warnings) = if all_failed {
            (
                None,
                vec![Warning {
                    path: String::new(),
                    code: NEEDS_CHECK.to_owned(),
                }],
            )
        } else {
            let (value, warnings) = join_pages(&reads);
            (Some(value), warnings)
        };
        tracing::info!(job_id = %context.id, pages = total, "the transcript pages were read");
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta,
            output,
            warnings,
        })
    }
}

impl JobHandler for TranscriptHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
