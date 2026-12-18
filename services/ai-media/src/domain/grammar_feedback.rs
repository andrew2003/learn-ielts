//! `grammar.feedback`: a model's remarks on one sentence a learner wrote. The remarks are shown
//! only when their quote is really in the sentence, and every quote is the learner's own words.
//! There is no score and no verdict. The sentence is data, never an instruction, and it is never
//! logged or put in an event.

use std::collections::{BTreeMap, HashSet};

use common::taxonomy::resolve_error_code;
use serde::Deserialize;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use super::codes::JobError;
use super::grammar_exercises::{invalid, parse_codes, topic_level};
use super::shape::{Field, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "grammar.feedback";
pub const SCHEMA: &str = "grammar_feedback@1";
pub const MAX_TASK_CHARS: usize = 300;
pub const MAX_SENTENCE_CHARS: usize = 500;
/// Most issues returned for one sentence.
pub const MAX_ISSUES: usize = 5;
const MAX_REPLY_ISSUES: usize = 20;
const MAX_QUOTE_CHARS: usize = 500;
const MAX_CORRECTION_CHARS: usize = 500;
const MAX_EXPLANATION_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub topic_code: String,
    pub error_codes: Vec<String>,
    pub task_en: String,
    pub sentence: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInput {
    topic_code: String,
    error_codes: Vec<String>,
    task_en: String,
    sentence: String,
}

pub fn parse_input(value: &Value) -> Result<Request, JobError> {
    let raw: RawInput = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let fits = |text: &str, max: usize| !text.trim().is_empty() && text.chars().count() <= max;
    let codes = parse_codes(&raw.error_codes).ok_or_else(invalid)?;
    if topic_level(&raw.topic_code).is_none()
        || !fits(&raw.task_en, MAX_TASK_CHARS)
        || !fits(&raw.sentence, MAX_SENTENCE_CHARS)
    {
        return Err(invalid());
    }
    Ok(Request {
        topic_code: raw.topic_code,
        error_codes: codes.iter().map(ToString::to_string).collect(),
        task_en: raw.task_en.trim().to_owned(),
        sentence: raw.sentence.trim().to_owned(),
    })
}

pub fn reply_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "issues",
        Shape::array(Shape::Any, MAX_REPLY_ISSUES),
    )])
}

/// The one text part of the request: the sentence, and the task it answers, inside marker lines.
pub fn user_text(request: &Request) -> String {
    format!(
        "<<<TOPIC>>>\n{}\nCodes: {}\n<<<TASK>>>\n{}\n<<<SENTENCE>>>\n{}\n<<<END>>>",
        request.topic_code,
        request.error_codes.join(", "),
        plain(&request.task_en),
        plain(&request.sentence)
    )
}

/// NFC and single spaces: the form in which a quote is looked for in the sentence.
pub fn collapse(text: &str) -> String {
    text.nfc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Deserialize)]
struct RawIssue {
    quote: String,
    error_code: String,
    correction: String,
    explanation_vi: String,
    explanation_en: String,
    #[serde(default)]
    unsure: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub quote: String,
    pub error_code: String,
    pub correction: String,
    pub explanation_vi: String,
    pub explanation_en: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DropCode {
    QuoteNotInSentence,
    BadIssue,
}

impl DropCode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::QuoteNotInSentence => "QUOTE_NOT_IN_SENTENCE",
            Self::BadIssue => "BAD_ISSUE",
        }
    }
}

fn fits(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

/// The output of a reply that passed [`reply_shape`].
pub fn output_of(reply: &Value, request: &Request) -> Value {
    let sentence = collapse(&request.sentence);
    let entries = reply
        .get("issues")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut dropped: BTreeMap<DropCode, usize> = BTreeMap::new();
    let mut issues: Vec<Issue> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut needs_check = false;
    for entry in entries {
        let Ok(raw) = serde_json::from_value::<RawIssue>(entry.clone()) else {
            *dropped.entry(DropCode::BadIssue).or_default() += 1;
            continue;
        };
        let quote = collapse(&raw.quote);
        let correction = raw.correction.trim().to_owned();
        let explanation_vi = raw.explanation_vi.trim().to_owned();
        let explanation_en = raw.explanation_en.trim().to_owned();
        if !fits(&quote, MAX_QUOTE_CHARS)
            || !fits(&correction, MAX_CORRECTION_CHARS)
            || !fits(&explanation_vi, MAX_EXPLANATION_CHARS)
            || !fits(&explanation_en, MAX_EXPLANATION_CHARS)
        {
            *dropped.entry(DropCode::BadIssue).or_default() += 1;
            continue;
        }
        if !sentence.contains(&quote) {
            *dropped.entry(DropCode::QuoteNotInSentence).or_default() += 1;
            continue;
        }
        let resolved = resolve_error_code(&raw.error_code);
        let error_code = resolved.value.to_string();
        if !seen.insert((quote.clone(), error_code.clone())) {
            continue;
        }
        needs_check |= resolved.needs_check || raw.unsure;
        if issues.len() < MAX_ISSUES {
            issues.push(Issue {
                quote,
                error_code,
                correction,
                explanation_vi,
                explanation_en,
            });
        }
    }
    needs_check |= !dropped.is_empty();
    let dropped: Vec<Value> = dropped
        .iter()
        .map(|(code, count)| json!({"code": code.as_str(), "count": count}))
        .collect();
    json!({
        "state_ok": issues.is_empty() && !needs_check,
        "needs_check": needs_check,
        "issues": issues.iter().map(|issue| json!({
            "quote": issue.quote,
            "error_code": issue.error_code,
            "correction": issue.correction,
            "explanation": {"vi": issue.explanation_vi, "en": issue.explanation_en},
        })).collect::<Vec<_>>(),
        "ai": true,
        "dropped": dropped,
    })
}
