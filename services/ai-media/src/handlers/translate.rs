//! `translate.sentences`: one call that turns up to twenty transcript sentences into Vietnamese
//! and/or plain English. Nothing else is read; the text of a sentence and of a translation is never
//! logged.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobOutput, NEEDS_CHECK, Warning};
use crate::domain::prompts::prompt_for;
use crate::domain::translate::{
    self, keep_items, output_json, parse_input, reply_shape, user_text,
};
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::translate::{KIND, SCHEMA};
const MAX_TOKENS: u32 = 4000;

pub struct TranslateHandler {
    adapters: Arc<AdapterSet>,
}

impl TranslateHandler {
    pub fn new(adapters: Arc<AdapterSet>) -> Self {
        Self { adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input = parse_input(&context.input)?;
        context.user_id.ok_or_else(translate::invalid)?;
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;

        context.set_step("translate").await;
        let request = LlmRequest::new(
            &profile.model,
            &system,
            vec![LlmPart::Text(user_text(&input))],
            MAX_TOKENS,
        );
        let reply = call_structured(
            client.as_ref(),
            request,
            &reply_shape(),
            &profile,
            context.attempt,
        )
        .await?;
        let (output, warnings) = match &reply.output {
            None => (
                None,
                vec![Warning {
                    path: String::new(),
                    code: NEEDS_CHECK.to_owned(),
                }],
            ),
            Some(value) => {
                let (items, warnings) = keep_items(&input, value);
                (Some(output_json(&input, items)), warnings)
            }
        };
        tracing::info!(
            job_id = %context.id,
            sentences = input.sentences.len(),
            warnings = warnings.len(),
            "the sentences were translated"
        );
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta: reply.meta,
            output,
            warnings,
        })
    }
}

impl JobHandler for TranslateHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
