//! `grammar.feedback`: one call about one sentence of a learner. The caller checks whose answer it
//! is; the sentence and the remarks are never logged. The output is feedback only: no score.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::grammar_exercises::invalid;
use crate::domain::grammar_feedback::{output_of, parse_input, reply_shape, user_text};
use crate::domain::output::{JobOutput, NEEDS_CHECK, Warning};
use crate::domain::prompts::prompt_for;
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::grammar_feedback::{KIND, SCHEMA};
const MAX_TOKENS: u32 = 2000;

pub struct GrammarFeedbackHandler {
    adapters: Arc<AdapterSet>,
}

impl GrammarFeedbackHandler {
    pub fn new(adapters: Arc<AdapterSet>) -> Self {
        Self { adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let request = parse_input(&context.input)?;
        context.user_id.ok_or_else(invalid)?;
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;

        context.set_step("feedback").await;
        let reply = call_structured(
            client.as_ref(),
            LlmRequest::new(
                &profile.model,
                &system,
                vec![LlmPart::Text(user_text(&request))],
                MAX_TOKENS,
            ),
            &reply_shape(),
            &profile,
            context.attempt,
        )
        .await?;
        let output = reply
            .output
            .as_ref()
            .map(|value| output_of(value, &request));
        let warnings = if output.is_none() {
            vec![Warning {
                path: String::new(),
                code: NEEDS_CHECK.to_owned(),
            }]
        } else {
            Vec::new()
        };
        tracing::info!(
            job_id = %context.id,
            answered = output.is_some(),
            "the sentence was checked"
        );
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta: reply.meta,
            output,
            warnings,
        })
    }
}

impl JobHandler for GrammarFeedbackHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
