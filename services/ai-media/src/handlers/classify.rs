//! `import.classify`: the topic, the setting and accent of each part and the question type of each
//! group of a completed Listening test, only from the fixed lists and only where the model is
//! sure. The test is read from `content` while the job runs; a label the user set is never asked
//! and never returned. A reply that cannot be read twice leaves the labels empty and the job
//! succeeds with `NEEDS_CHECK`: nothing is guessed.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::material::{ClassifyMaterial, ClassifyRequest};
use crate::adapters::structured::call_structured;
use crate::domain::classify::{
    self, Kept, keep_labels, output_json, parse_input, reply_shape, user_text,
};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobMeta, JobOutput, NEEDS_CHECK, Warning};
use crate::domain::profile::classify_min_confidence;
use crate::domain::prompts::prompt_for;
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::classify::{KIND, SCHEMA};
const MAX_TOKENS: u32 = 3000;

pub struct ClassifyHandler {
    material: Arc<dyn ClassifyMaterial>,
    adapters: Arc<AdapterSet>,
}

impl ClassifyHandler {
    pub fn new(material: Arc<dyn ClassifyMaterial>, adapters: Arc<AdapterSet>) -> Self {
        Self { material, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input = parse_input(&context.input)?;
        context.user_id.ok_or_else(classify::invalid)?;
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let min_confidence = classify_min_confidence(&profile);

        context.set_step("read_material").await;
        let material = self
            .material
            .fetch(&ClassifyRequest {
                version_id: input.version_id,
                job_id: context.id,
                trace_id: context.trace_id.clone(),
            })
            .await?;
        if material.version_id != input.version_id {
            return Err(classify::invalid());
        }
        let mut meta = JobMeta::new(
            client.provider(),
            &profile.model,
            Some(profile.prompt_version),
            client.account(),
            context.attempt,
        );
        if material.nothing_to_ask() {
            let output = output_json(&material, min_confidence, &Kept::default());
            tracing::info!(
                job_id = %context.id,
                version_id = %input.version_id,
                skipped_user_set = material.skipped_user_set,
                "nothing to label: the user set every label"
            );
            return Ok(JobOutput {
                schema: SCHEMA.to_owned(),
                meta,
                output: Some(output),
                warnings: Vec::new(),
            });
        }

        context.set_step("classify").await;
        let request = LlmRequest::new(
            &profile.model,
            &system,
            vec![LlmPart::Text(user_text(&material))],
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
        meta.calls = reply.meta.calls;
        meta.input_tokens = reply.meta.input_tokens;
        meta.output_tokens = reply.meta.output_tokens;
        meta.issues = reply.meta.issues.clone();
        let (output, warnings) = match &reply.output {
            None => (
                None,
                vec![Warning {
                    path: String::new(),
                    code: NEEDS_CHECK.to_owned(),
                }],
            ),
            Some(value) => {
                let kept = keep_labels(&material, value, min_confidence);
                meta.issues.extend(kept.issues.iter().cloned());
                (
                    Some(output_json(&material, min_confidence, &kept)),
                    kept.warnings,
                )
            }
        };
        tracing::info!(
            job_id = %context.id,
            version_id = %input.version_id,
            parts = material.parts.len(),
            groups = material.groups.len(),
            warnings = warnings.len(),
            "the labels were made"
        );
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta,
            output,
            warnings,
        })
    }
}

impl JobHandler for ClassifyHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
