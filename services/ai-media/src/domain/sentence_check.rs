//! `vocab.sentence_check`: a model's opinion on how a learner used a phrase in a sentence of their
//! own. This file holds the rules with no network. The sentence is data, never an instruction;
//! neither it nor the comments are logged or put in an event.

use serde::Deserialize;
use serde_json::{Value, json};

use super::codes::{JobCode, JobError};
use super::shape::{Field, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "vocab.sentence_check";
pub const SCHEMA: &str = "sentence_check@1";
pub const MAX_PHRASE_CHARS: usize = 100;
pub const MAX_SENTENCE_CHARS: usize = 500;
const MAX_REPLY_CHARS: usize = 500;

pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub phrase: String,
    pub sentence: String,
}

pub fn parse_input(value: &Value) -> Result<Input, JobError> {
    let input: Input = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let fits = |text: &str, max: usize| !text.trim().is_empty() && text.chars().count() <= max;
    if !fits(&input.phrase, MAX_PHRASE_CHARS) || !fits(&input.sentence, MAX_SENTENCE_CHARS) {
        return Err(invalid());
    }
    Ok(input)
}

pub fn reply_shape() -> Shape {
    let text = || Shape::Str {
        max_len: MAX_REPLY_CHARS,
    };
    Shape::Object(vec![
        Field::required(
            "verdict",
            Shape::Enum(vec!["correct", "needs_work", "unsure"]),
        ),
        Field::required("comment_vi", text()),
        Field::required("comment_en", text()),
        Field::optional("suggestion", Shape::nullable(text())),
    ])
}

/// The one text part of the request: the phrase and the sentence inside marker lines.
pub fn user_text(input: &Input) -> String {
    format!(
        "<<<PHRASE>>>\n{}\n<<<SENTENCE>>>\n{}\n<<<END>>>",
        plain(input.phrase.trim()),
        plain(input.sentence.trim())
    )
}

/// The output of a reply that passed [`reply_shape`]: `suggestion` is always there, `null` when
/// the model offers no better sentence.
pub fn output_of(reply: &Value) -> Value {
    let suggestion = reply
        .get("suggestion")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty());
    json!({
        "verdict": reply.get("verdict"),
        "comment_vi": reply.get("comment_vi"),
        "comment_en": reply.get("comment_en"),
        "suggestion": suggestion,
    })
}
