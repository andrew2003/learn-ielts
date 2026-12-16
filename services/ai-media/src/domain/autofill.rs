//! `vocab.autofill`: one call that fills the empty fields of a vocabulary card. This file holds the
//! rules with no network: the input, the text sent to the model and what is kept of its reply. The
//! word, its context and the meanings are never logged and never put in an event.

use std::collections::BTreeSet;

use common::taxonomy::Topic;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::codes::{JobCode, JobError};
use super::output::{NEEDS_CHECK, Warning};
use super::shape::{Field, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "vocab.autofill";
pub const SCHEMA: &str = "vocab_autofill@1";
pub const MAX_WORD_CHARS: usize = 100;
const MAX_POS_CHARS: usize = 40;
pub const MAX_CONTEXT_CHARS: usize = 500;
pub const MAX_MEANING_CHARS: usize = 500;
const MAX_IPA_CHARS: usize = 60;
const MAX_LIST_ITEMS: usize = 10;
const MAX_LIST_ITEM_CHARS: usize = 200;

const POS: [&str; 11] = [
    "noun",
    "verb",
    "adjective",
    "adverb",
    "preposition",
    "conjunction",
    "pronoun",
    "determiner",
    "interjection",
    "phrase",
    "other",
];
const CEFR: [&str; 6] = ["A1", "A2", "B1", "B2", "C1", "C2"];

pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wanted {
    Pos,
    IpaUk,
    IpaUs,
    MeaningVi,
    MeaningEn,
    WordFamily,
    Paraphrases,
    Collocations,
    Topic,
    Cefr,
}

impl Wanted {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pos => "pos",
            Self::IpaUk => "ipa_uk",
            Self::IpaUs => "ipa_us",
            Self::MeaningVi => "meaning_vi",
            Self::MeaningEn => "meaning_en",
            Self::WordFamily => "word_family",
            Self::Paraphrases => "paraphrases",
            Self::Collocations => "collocations",
            Self::Topic => "topic",
            Self::Cefr => "cefr",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub word: String,
    pub pos: Option<String>,
    pub context: Option<String>,
    pub meaning_en: Option<String>,
    pub meaning_vi: Option<String>,
    pub want: Vec<Wanted>,
}

/// The job input. A word, what is already known about it and the fields to fill, each once.
pub fn parse_input(value: &Value) -> Result<Input, JobError> {
    let input: Input = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let distinct: BTreeSet<Wanted> = input.want.iter().copied().collect();
    let fits = |text: &Option<String>, max: usize| {
        text.as_ref().is_none_or(|text| text.chars().count() <= max)
    };
    if input.word.trim().is_empty()
        || input.word.chars().count() > MAX_WORD_CHARS
        || !fits(&input.pos, MAX_POS_CHARS)
        || !fits(&input.context, MAX_CONTEXT_CHARS)
        || !fits(&input.meaning_en, MAX_MEANING_CHARS)
        || !fits(&input.meaning_vi, MAX_MEANING_CHARS)
        || input.want.is_empty()
        || distinct.len() != input.want.len()
    {
        return Err(invalid());
    }
    Ok(input)
}

/// What the model must return. `fields` is checked one by one in [`keep_fields`], so that one bad
/// field does not lose the others.
pub fn reply_shape() -> Shape {
    Shape::Object(vec![
        Field::required("known", Shape::Bool),
        Field::optional("fields", Shape::Any),
    ])
}

/// The one text part of the request: the card inside marker lines, then the fields to fill.
pub fn user_text(input: &Input) -> String {
    let mut text = format!("<<<CARD>>>\nword: {}\n", plain(&input.word));
    for (name, value) in [
        ("part of speech", &input.pos),
        ("context", &input.context),
        ("meaning_en", &input.meaning_en),
        ("meaning_vi", &input.meaning_vi),
    ] {
        if let Some(value) = value {
            text.push_str(&format!("{name}: {}\n", plain(value)));
        }
    }
    let want: Vec<&str> = input.want.iter().map(|name| name.as_str()).collect();
    text.push_str(&format!("<<<END>>>\nFill: {}", want.join(", ")));
    text
}

fn bounded(value: &Value, max: usize) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.chars().count() <= max)
}

fn ipa(value: &Value) -> Option<&str> {
    let text = value.as_str()?.trim();
    let text = text
        .strip_prefix('/')
        .and_then(|inner| inner.strip_suffix('/'))
        .or_else(|| {
            text.strip_prefix('[')
                .and_then(|inner| inner.strip_suffix(']'))
        })
        .unwrap_or(text)
        .trim();
    let fits = !text.is_empty()
        && text.chars().count() <= MAX_IPA_CHARS
        && !text.chars().any(char::is_control);
    fits.then_some(text)
}

/// The good items of a list: trimmed, distinct without regard to case, never the word itself.
fn list(value: &Value, word: &str) -> Option<Value> {
    let mut seen = BTreeSet::from([word.trim().to_lowercase()]);
    let items: Vec<&str> = value
        .as_array()?
        .iter()
        .filter_map(|item| bounded(item, MAX_LIST_ITEM_CHARS))
        .filter(|item| seen.insert(item.to_lowercase()))
        .take(MAX_LIST_ITEMS)
        .collect();
    (!items.is_empty()).then(|| json!(items))
}

fn checked(name: Wanted, value: &Value, word: &str) -> Option<Value> {
    let one_of = |allowed: &[&str]| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| allowed.contains(text))
            .map(Value::from)
    };
    match name {
        Wanted::Pos => one_of(&POS),
        Wanted::Cefr => one_of(&CEFR),
        Wanted::Topic => Topic::parse(value.as_str()?.trim()).map(|topic| json!(topic.as_str())),
        Wanted::IpaUk | Wanted::IpaUs => ipa(value).map(Value::from),
        Wanted::MeaningVi | Wanted::MeaningEn => bounded(value, MAX_MEANING_CHARS).map(Value::from),
        Wanted::WordFamily | Wanted::Paraphrases | Wanted::Collocations => list(value, word),
    }
}

fn needs_check(path: String) -> Warning {
    Warning {
        path,
        code: NEEDS_CHECK.to_owned(),
    }
}

/// The output of a reply that passed `reply_shape`. It holds only wanted fields, whatever the model
/// sent; a wanted field that is missing or wrong is named in a warning.
pub fn keep_fields(input: &Input, reply: &Value) -> (Value, Vec<Warning>) {
    if reply.get("known").and_then(Value::as_bool) != Some(true) {
        let output = json!({"known": false, "fields": {}});
        return (output, vec![needs_check(String::new())]);
    }
    let mut fields = Map::new();
    let mut warnings = Vec::new();
    for name in &input.want {
        let key = name.as_str();
        match reply
            .get("fields")
            .and_then(|sent| sent.get(key))
            .and_then(|value| checked(*name, value, &input.word))
        {
            Some(value) => {
                fields.insert(key.to_owned(), value);
            }
            None => warnings.push(needs_check(format!("fields.{key}"))),
        }
    }
    (json!({"known": true, "fields": fields}), warnings)
}
