//! What a handler returns and what is stored with it.

use serde::Serialize;
use serde_json::Value;

use super::page_input::PageSources;
use super::shape::ShapeIssue;

/// A note on one place of the output: `NEEDS_CHECK` or `LOW_CONFIDENCE`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warning {
    pub path: String,
    pub code: String,
}

pub const NEEDS_CHECK: &str = "NEEDS_CHECK";

/// A problem of the shape, kept as a place and a code only (the model's text is dropped).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IssueEntry {
    pub path: String,
    pub code: &'static str,
}

impl From<&ShapeIssue> for IssueEntry {
    fn from(issue: &ShapeIssue) -> Self {
        Self {
            path: issue.path.clone(),
            code: issue.code.as_str(),
        }
    }
}

/// Where the output came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobMeta {
    pub provider: String,
    pub model: String,
    pub prompt_version: Option<u32>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: Option<f64>,
    pub attempts: u32,
    pub calls: u32,
    pub account: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<IssueEntry>,
    /// Only the kinds that read pages: how many were sent as text and how many as images.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_sources: Option<PageSources>,
}

impl JobMeta {
    /// No call made yet.
    pub fn new(
        provider: &str,
        model: &str,
        prompt_version: Option<u32>,
        account: &str,
        attempts: u32,
    ) -> Self {
        Self {
            provider: provider.to_owned(),
            model: model.to_owned(),
            prompt_version,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: None,
            attempts,
            calls: 0,
            account: account.to_owned(),
            issues: Vec::new(),
            page_sources: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobOutput {
    /// Name and version of the output shape, for example `listening_section@1`.
    pub schema: String,
    pub meta: JobMeta,
    pub output: Option<Value>,
    pub warnings: Vec<Warning>,
}
