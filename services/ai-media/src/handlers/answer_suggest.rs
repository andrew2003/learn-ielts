//! `import.answer_suggest`: proposed answers, with the transcript sentences that carry them, for
//! the questions of a Listening import draft that have none. The material comes from `content`
//! while the job runs and holds no answer and no correct letter. A proposal that is not grounded
//! in the transcript is dropped and noted as `NEEDS_CHECK`; a batch the model cannot answer is
//! `NEEDS_CHECK` too, and the job goes on.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::material::{MaterialRequest, MaterialSource};
use crate::adapters::structured::call_structured;
use crate::domain::answer_suggest::{
    self, Suggestion, keep_answers, parse_input, plan, reply_shape, user_text,
};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{IssueEntry, JobMeta, JobOutput, NEEDS_CHECK, Warning};
use crate::domain::profile::answer_min_confidence;
use crate::domain::prompts::prompt_for;
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::answer_suggest::{KIND, SCHEMA};
const MAX_TOKENS: u32 = 3000;

pub struct AnswerSuggestHandler {
    material: Arc<dyn MaterialSource>,
    adapters: Arc<AdapterSet>,
}

impl AnswerSuggestHandler {
    pub fn new(material: Arc<dyn MaterialSource>, adapters: Arc<AdapterSet>) -> Self {
        Self { material, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input = parse_input(&context.input)?;
        context.user_id.ok_or_else(answer_suggest::invalid)?;
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let min_confidence = answer_min_confidence(&profile);
        let shape = reply_shape();

        context.set_step("read_material").await;
        let material = self
            .material
            .fetch_unanswered(&MaterialRequest {
                import_id: input.import_id,
                job_id: context.id,
                trace_id: context.trace_id.clone(),
            })
            .await?;
        let batches = plan(&material, input.only_numbers.as_deref());

        context.set_step("suggest_answers").await;
        let mut meta = JobMeta::new(
            client.provider(),
            &profile.model,
            Some(profile.prompt_version),
            client.account(),
            context.attempt,
        );
        let mut kept: Vec<Suggestion> = Vec::new();
        let mut warnings: Vec<Warning> = Vec::new();
        let mut skipped = 0usize;
        let mut failed = 0usize;
        let total = batches.len();
        for (done, batch) in batches.iter().enumerate() {
            let path = batch.path();
            let request = LlmRequest::new(
                &profile.model,
                &system,
                vec![LlmPart::Text(user_text(&material, batch))],
                MAX_TOKENS,
            );
            let reply =
                call_structured(client.as_ref(), request, &shape, &profile, context.attempt)
                    .await?;
            meta.calls += reply.meta.calls;
            meta.input_tokens += reply.meta.input_tokens;
            meta.output_tokens += reply.meta.output_tokens;
            for issue in &reply.meta.issues {
                meta.issues.push(IssueEntry {
                    path: if issue.path.is_empty() {
                        path.clone()
                    } else {
                        format!("{path}.{}", issue.path)
                    },
                    code: issue.code,
                });
            }
            match &reply.output {
                None => {
                    failed += 1;
                    warnings.push(Warning {
                        path,
                        code: NEEDS_CHECK.to_owned(),
                    });
                }
                Some(value) => {
                    let found = keep_answers(&material, batch, value, min_confidence, &path);
                    skipped += found.dropped.len();
                    warnings.extend(found.dropped);
                    kept.extend(found.kept);
                }
            }
            let share =
                u64::try_from(done + 1).unwrap_or(0) * 85 / u64::try_from(total).unwrap_or(1);
            context
                .report_progress(u8::try_from(10 + share).unwrap_or(95))
                .await;
        }

        let (output, warnings) = if total > 0 && failed == total {
            (
                None,
                vec![Warning {
                    path: String::new(),
                    code: NEEDS_CHECK.to_owned(),
                }],
            )
        } else {
            (
                Some(answer_suggest::output_json(
                    material.draft_revision,
                    min_confidence,
                    skipped,
                    &kept,
                )),
                warnings,
            )
        };
        tracing::info!(
            job_id = %context.id,
            import_id = %input.import_id,
            questions = material.questions.len(),
            groups = total,
            groups_failed = failed,
            proposals = kept.len(),
            "the answers were proposed"
        );
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta,
            output,
            warnings,
        })
    }
}

impl JobHandler for AnswerSuggestHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
