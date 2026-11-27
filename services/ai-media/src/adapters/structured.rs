//! Asking a model for JSON of a known shape. A wrong shape is asked again once; still wrong, the
//! caller gets no output and a list of problems (paths and codes), and the job goes on.

use serde_json::Value;

use super::llm::{LlmClient, LlmPart, LlmRequest};
use crate::domain::codes::ProviderError;
use crate::domain::output::{IssueEntry, JobMeta, JobOutput, NEEDS_CHECK, Warning};
use crate::domain::profile::ProfileSnapshot;
use crate::domain::shape::{Shape, ShapeIssue, parse_model_json};

/// Model calls made for one answer: the first and one more after a wrong shape.
pub const MAX_CALLS: u32 = 2;
pub const ASK_AGAIN: &str = "Your last reply did not fit the required JSON shape. \
    Reply again with only the JSON value, with no other text.";

#[derive(Debug, Clone, PartialEq)]
pub struct StructuredReply {
    pub output: Option<Value>,
    pub issues: Vec<ShapeIssue>,
    pub meta: JobMeta,
}

impl StructuredReply {
    /// A right shape is the output; a wrong one is `output: null` with `NEEDS_CHECK`.
    pub fn into_job_output(self, schema: &str) -> JobOutput {
        let warnings = if self.output.is_none() {
            vec![Warning {
                path: String::new(),
                code: NEEDS_CHECK.to_owned(),
            }]
        } else {
            Vec::new()
        };
        JobOutput {
            schema: schema.to_owned(),
            meta: self.meta,
            output: self.output,
            warnings,
        }
    }
}

pub async fn call_structured(
    client: &dyn LlmClient,
    mut request: LlmRequest,
    shape: &Shape,
    profile: &ProfileSnapshot,
    attempt: u32,
) -> Result<StructuredReply, ProviderError> {
    request.expected_example = Some(shape.example());
    let mut meta = JobMeta::new(
        client.provider(),
        &profile.model,
        Some(profile.prompt_version),
        client.account(),
        attempt,
    );
    let mut issues: Vec<ShapeIssue> = Vec::new();
    for call in 1..=MAX_CALLS {
        let reply = client.complete(&request).await?;
        meta.calls = call;
        meta.input_tokens += reply.input_tokens;
        meta.output_tokens += reply.output_tokens;
        let checked = parse_model_json(&reply.text)
            .map_err(|issue| vec![issue])
            .and_then(|value| shape.check(&value));
        match checked {
            Ok(output) => {
                return Ok(StructuredReply {
                    output: Some(output),
                    issues: Vec::new(),
                    meta,
                });
            }
            Err(found) => issues = found,
        }
        if call < MAX_CALLS {
            request.parts.push(LlmPart::Text(ASK_AGAIN.to_owned()));
        }
    }
    meta.issues = issues.iter().map(IssueEntry::from).collect();
    Ok(StructuredReply {
        output: None,
        issues,
        meta,
    })
}
