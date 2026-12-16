//! `listening.compose`: one easy Part 1 lesson as text. Step `write` asks the model for the lesson,
//! step `check` runs the mechanical rules (every answer is in its evidence, the word limit, the
//! level table), step `solve` asks a second, independent call to answer the questions from the
//! transcript alone, and step `assemble` keeps the questions on which both agree. A lesson that
//! keeps too few questions is dropped whole: the job succeeds with no output and `NEEDS_CHECK`.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::compose::{
    self, Lesson, apply_self_check, assemble, check_lesson, issues_of, level_spec, parse_input,
    solver_shape, solver_text, writer_shape, writer_text,
};
use crate::domain::output::{IssueEntry, JobMeta, JobOutput, NEEDS_CHECK, Warning};
use crate::domain::prompts::{compose_check_prompt, prompt_for};
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::compose::{KIND, SCHEMA};
const WRITER_TOKENS: u32 = 6000;
const SOLVER_TOKENS: u32 = 2000;

pub struct ComposeHandler {
    adapters: Arc<AdapterSet>,
}

fn dropped(meta: JobMeta, issues: Vec<IssueEntry>) -> JobOutput {
    let mut meta = meta;
    meta.issues.extend(issues);
    JobOutput {
        schema: SCHEMA.to_owned(),
        meta,
        output: None,
        warnings: vec![Warning {
            path: String::new(),
            code: NEEDS_CHECK.to_owned(),
        }],
    }
}

impl ComposeHandler {
    pub fn new(adapters: Arc<AdapterSet>) -> Self {
        Self { adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input = parse_input(&context.input)?;
        context.user_id.ok_or_else(compose::invalid)?;
        let spec = level_spec(input.level).ok_or_else(compose::invalid)?;
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;
        let writer_prompt = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let solver_prompt = compose_check_prompt(profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let mut meta = JobMeta::new(
            client.provider(),
            &profile.model,
            Some(profile.prompt_version),
            client.account(),
            context.attempt,
        );

        context.set_step("write").await;
        let written = call_structured(
            client.as_ref(),
            LlmRequest::new(
                &profile.model,
                &writer_prompt,
                vec![LlmPart::Text(writer_text(&input, spec))],
                WRITER_TOKENS,
            ),
            &writer_shape(),
            &profile,
            context.attempt,
        )
        .await?;
        meta.calls += written.meta.calls;
        meta.input_tokens += written.meta.input_tokens;
        meta.output_tokens += written.meta.output_tokens;
        let Some(lesson) = written.output.as_ref().and_then(Lesson::from_value) else {
            meta.issues.extend(written.meta.issues);
            return Ok(dropped(meta, Vec::new()));
        };
        context.report_progress(40).await;

        context.set_step("check").await;
        let mut checked = check_lesson(&lesson, spec);
        if !checked.lesson_issues.is_empty() || checked.kept.len() < spec.keep_min {
            let too_few = checked.lesson_issues.is_empty();
            return Ok(dropped(meta, issues_of(&checked, too_few)));
        }
        context.report_progress(55).await;

        context.set_step("solve").await;
        let solved = call_structured(
            client.as_ref(),
            LlmRequest::new(
                &profile.model,
                &solver_prompt,
                vec![LlmPart::Text(solver_text(&lesson, &checked.kept, spec))],
                SOLVER_TOKENS,
            ),
            &solver_shape(),
            &profile,
            context.attempt,
        )
        .await?;
        meta.calls += solved.meta.calls;
        meta.input_tokens += solved.meta.input_tokens;
        meta.output_tokens += solved.meta.output_tokens;
        let Some(answers) = &solved.output else {
            meta.issues.extend(solved.meta.issues);
            return Ok(dropped(meta, Vec::new()));
        };
        context.report_progress(80).await;

        context.set_step("assemble").await;
        let candidates = std::mem::take(&mut checked.kept);
        let kept = apply_self_check(candidates, answers, &mut checked.dropped);
        if kept.len() < spec.keep_min {
            return Ok(dropped(meta, issues_of(&checked, true)));
        }
        let assembled = assemble(&lesson, spec, &input, &kept, &checked);
        let warnings = if assembled.warn_topic {
            vec![Warning {
                path: "topic".to_owned(),
                code: NEEDS_CHECK.to_owned(),
            }]
        } else {
            Vec::new()
        };
        tracing::info!(
            job_id = %context.id,
            level = spec.level,
            asked = checked.asked,
            kept = kept.len(),
            "the lesson was composed"
        );
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta,
            output: Some(assembled.output),
            warnings,
        })
    }
}

impl JobHandler for ComposeHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
