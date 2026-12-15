//! `import.ocr`: the pages of one Test, and its answer-key pages, go to a model in one call; what
//! comes back is the whole Listening section as data. Only the pages the caller lists are read,
//! from the import's own folder, so no other page can reach a model.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use uuid::Uuid;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::object_store::{KeyRules, ObjectStore};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::listening::{arrange, model_shape};
use crate::domain::output::JobOutput;
use crate::domain::page_input::{PageSources, read_page};
use crate::domain::prompts::prompt_for;
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::listening::{KIND, SCHEMA};
pub const MAX_QUESTION_PAGES: usize = 10;
pub const MAX_ANSWER_PAGES: usize = 4;
const MAX_TOKENS: u32 = 8000;

pub struct RecognizeHandler {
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
    skill: String,
    question_pages: Vec<PageRef>,
    #[serde(default)]
    answer_pages: Vec<PageRef>,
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

/// The one sentence that goes with the images. It holds two counts and nothing from the caller.
pub fn page_sentence(question_pages: usize, answer_pages: usize) -> String {
    if answer_pages == 0 {
        format!("All {question_pages} images are question pages. No answer key is given.")
    } else {
        format!(
            "The first {question_pages} images are question pages. The last {answer_pages} \
             images are answer key pages."
        )
    }
}

impl RecognizeHandler {
    pub fn new(store: Arc<dyn ObjectStore>, adapters: Arc<AdapterSet>) -> Self {
        Self { store, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if input.skill != "listening"
            || input.question_pages.is_empty()
            || input.question_pages.len() > MAX_QUESTION_PAGES
            || input.answer_pages.len() > MAX_ANSWER_PAGES
        {
            return Err(invalid());
        }
        let mut numbers: Vec<u32> = Vec::new();
        let mut listed: Vec<(&PageRef, &'static str)> = Vec::new();
        for page in input.question_pages.iter().chain(&input.answer_pages) {
            if page.pdf_page == 0 || numbers.contains(&page.pdf_page) {
                return Err(invalid());
            }
            numbers.push(page.pdf_page);
            if !rules.may_read_import(input.import_id, &page.image_key) {
                return Err(invalid());
            }
            listed.push((page, media_type(&page.image_key).ok_or_else(invalid)?));
        }
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;

        context.set_step("read_pages").await;
        let mut sources = PageSources::default();
        let mut parts = Vec::with_capacity(listed.len() + 1);
        parts.push(LlmPart::Text(page_sentence(
            input.question_pages.len(),
            input.answer_pages.len(),
        )));
        for (page, media) in listed {
            parts.push(
                read_page(
                    self.store.as_ref(),
                    &page.image_key,
                    media,
                    page.pdf_page,
                    &mut sources,
                )
                .await?,
            );
        }
        context.report_progress(30).await;

        context.set_step("read_section").await;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let request = LlmRequest::new(&profile.model, &system, parts, MAX_TOKENS);
        let reply = call_structured(
            client.as_ref(),
            request,
            &model_shape(),
            &profile,
            context.attempt,
        )
        .await?;

        context.set_step("arrange").await;
        let mut output = reply.into_job_output(SCHEMA);
        output.meta.page_sources = Some(sources);
        if let Some(value) = output.output.take() {
            let (value, warnings) = arrange(&value, !input.answer_pages.is_empty());
            output.output = Some(value);
            output.warnings.extend(warnings);
        }
        tracing::info!(
            job_id = %context.id,
            pages = numbers.len(),
            "the listening pages were read"
        );
        Ok(output)
    }
}

impl JobHandler for RecognizeHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r25_the_page_sentence_holds_only_counts() {
        assert_eq!(
            page_sentence(6, 1),
            "The first 6 images are question pages. The last 1 images are answer key pages."
        );
        assert!(page_sentence(3, 0).contains("No answer key"));
    }
}
