//! `grammar.exercises`: grammar exercises for one topic. Step `pool` takes what the shared pool
//! already holds for the topic and the learner, step `write` asks a model for the rest, step
//! `check` runs the format rules, step `solve` asks a second model to answer the items blind, and
//! step `store` keeps the items that passed in the pool. An item that fails any step is dropped,
//! never held, and an item that was not solved is never returned. No item text is logged.

use std::collections::HashSet;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::adapters::AdapterSet;
use crate::adapters::llm::{LlmPart, LlmRequest};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::grammar_exercises::{
    Checks, DropCode, Item, Request, Tally, asked_for, check_item, judge, new_item, output_json,
    parse_input, pool_item, solver_shape, solver_text, writer_shape, writer_text,
};
use crate::domain::output::{JobMeta, JobOutput, NEEDS_CHECK, Warning};
use crate::domain::profile::solver_model;
use crate::domain::prompts::{grammar_solve_prompt, prompt_for};
use crate::store::grammar_pool::{self, Stored};
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::grammar_exercises::{KIND, SCHEMA};
const WRITER_TOKENS: u32 = 8000;
const SOLVER_TOKENS: u32 = 4000;

pub struct GrammarExercisesHandler {
    adapters: Arc<AdapterSet>,
}

fn database(error: &sqlx::Error) -> JobError {
    tracing::error!(error = %error, "database error while making exercises");
    JobError::retryable(JobCode::Internal)
}

fn internal() -> JobError {
    JobError::permanent(JobCode::Internal)
}

/// The output of the job. With `warn` the job could not vouch for any new item: it returns the
/// pool items, or no output when there are none, and a `NEEDS_CHECK` warning.
fn finished(
    meta: JobMeta,
    items: Vec<Value>,
    tally: &Tally,
    checks: &Checks,
    warn: bool,
) -> JobOutput {
    let output = (!warn || !items.is_empty()).then(|| output_json(items, tally, checks));
    let warnings = if warn {
        vec![Warning {
            path: String::new(),
            code: NEEDS_CHECK.to_owned(),
        }]
    } else {
        Vec::new()
    };
    JobOutput {
        schema: SCHEMA.to_owned(),
        meta,
        output,
        warnings,
    }
}

fn add_calls(meta: &mut JobMeta, from: &JobMeta) {
    meta.calls += from.calls;
    meta.input_tokens += from.input_tokens;
    meta.output_tokens += from.output_tokens;
}

/// The items of the writer's reply that pass the format rules and are not repeats.
async fn format_checked(
    context: &JobContext,
    request: &Request,
    reply: &Value,
    pool_items: &[Value],
    tally: &mut Tally,
) -> Result<Vec<Item>, JobError> {
    let mut seen: HashSet<String> = request.avoid.clone();
    seen.extend(
        pool_items
            .iter()
            .filter_map(|item| item.get("hash").and_then(Value::as_str).map(str::to_owned)),
    );
    let mut candidates: Vec<Item> = Vec::new();
    let entries = reply
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for entry in entries {
        match check_item(entry, request) {
            Err(reason) => tally.add(reason),
            Ok(item) if seen.insert(item.hash.clone()) => candidates.push(item),
            Ok(_) => tally.add(DropCode::Duplicate),
        }
    }
    let hashes: Vec<String> = candidates.iter().map(|item| item.hash.clone()).collect();
    let held = grammar_pool::existing(context.pool(), &hashes)
        .await
        .map_err(|e| database(&e))?;
    candidates.retain(|item| {
        let new = !held.contains(&item.hash);
        if !new {
            tally.add(DropCode::Duplicate);
        }
        new
    });
    Ok(candidates)
}

impl GrammarExercisesHandler {
    pub fn new(adapters: Arc<AdapterSet>) -> Self {
        Self { adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let request = parse_input(&context.input)?;
        let profile = context.profile.clone().ok_or_else(internal)?;
        let client = self.adapters.llm_for(&profile)?;
        let writer_prompt = prompt_for(KIND, profile.prompt_version).ok_or_else(internal)?;
        let solver_prompt = grammar_solve_prompt(profile.prompt_version).ok_or_else(internal)?;
        let mut meta = JobMeta::new(
            client.provider(),
            &profile.model,
            Some(profile.prompt_version),
            client.account(),
            context.attempt,
        );
        let pool = context.pool();

        context.set_step("pool").await;
        let kinds: Vec<String> = request
            .kinds
            .iter()
            .map(|kind| (*kind).to_owned())
            .collect();
        let codes: Vec<String> = request.codes.iter().map(ToString::to_string).collect();
        let avoid: Vec<String> = request.avoid.iter().cloned().collect();
        let taken = grammar_pool::take(
            pool,
            &request.topic_code,
            &kinds,
            &codes,
            &avoid,
            i64::try_from(request.count).unwrap_or(i64::MAX),
        )
        .await
        .map_err(|e| database(&e))?;
        let mut items: Vec<Value> = taken.iter().filter_map(pool_item).collect();
        let mut checks = Checks {
            pool_used: items.len(),
            ..Checks::default()
        };
        let mut tally = Tally::default();
        let shortfall = request.count.saturating_sub(items.len());
        if shortfall == 0 {
            return Ok(finished(meta, items, &tally, &checks, false));
        }
        context.report_progress(15).await;

        context.set_step("write").await;
        checks.asked = asked_for(shortfall);
        let written = call_structured(
            client.as_ref(),
            LlmRequest::new(
                &profile.model,
                &writer_prompt,
                vec![LlmPart::Text(writer_text(&request, checks.asked))],
                WRITER_TOKENS,
            ),
            &writer_shape(),
            &profile,
            context.attempt,
        )
        .await?;
        add_calls(&mut meta, &written.meta);
        let Some(reply) = &written.output else {
            meta.issues.extend(written.meta.issues);
            return Ok(finished(meta, items, &tally, &checks, true));
        };
        context.report_progress(45).await;

        context.set_step("check").await;
        let candidates = format_checked(context, &request, reply, &items, &mut tally).await?;
        context.report_progress(60).await;

        let mut survivors: Vec<Item> = Vec::new();
        if !candidates.is_empty() {
            context.set_step("solve").await;
            let solved = call_structured(
                client.as_ref(),
                LlmRequest::new(
                    &solver_model(&profile),
                    &solver_prompt,
                    vec![LlmPart::Text(solver_text(&request, &candidates))],
                    SOLVER_TOKENS,
                ),
                &solver_shape(),
                &profile,
                context.attempt,
            )
            .await?;
            add_calls(&mut meta, &solved.meta);
            let Some(answers) = &solved.output else {
                meta.issues.extend(solved.meta.issues);
                return Ok(finished(meta, items, &tally, &checks, true));
            };
            checks.solved = true;
            let verdicts = judge(&candidates, answers);
            for (item, verdict) in candidates.into_iter().zip(verdicts) {
                match verdict {
                    Ok(()) => survivors.push(item),
                    Err(reason) => tally.add(reason),
                }
            }
        }
        context.report_progress(80).await;

        context.set_step("store").await;
        survivors.truncate(shortfall);
        let now = context.now();
        for item in survivors {
            let outcome = grammar_pool::store(pool, &request.topic_code, request.level, &item, now)
                .await
                .map_err(|e| database(&e))?;
            match outcome {
                Stored::Stored => {}
                Stored::Duplicate => {
                    tally.add(DropCode::Duplicate);
                    continue;
                }
                Stored::Full => tally.add(DropCode::PoolFull),
            }
            checks.kept += 1;
            items.push(new_item(&item));
        }
        tracing::info!(
            job_id = %context.id,
            asked = checks.asked,
            kept = checks.kept,
            pool_used = checks.pool_used,
            "the exercises were made"
        );
        Ok(finished(meta, items, &tally, &checks, false))
    }
}

impl JobHandler for GrammarExercisesHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
