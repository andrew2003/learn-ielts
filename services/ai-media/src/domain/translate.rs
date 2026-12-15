//! `translate.sentences`: Vietnamese and/or plain-English versions of up to twenty transcript
//! sentences. This file holds the rules with no network: the input, the text sent to the model and
//! what is kept of its reply. The sentences are text the learner may read; they are never logged and
//! never put in an event.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::codes::{JobCode, JobError};
use super::output::{NEEDS_CHECK, Warning};
use super::shape::{Field, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "translate.sentences";
pub const SCHEMA: &str = "translate@1";
pub const MAX_SENTENCES: usize = 20;
pub const MAX_SENTENCE_CHARS: usize = 500;
pub const MAX_TEXT_CHARS: usize = 600;
const MAX_ID_CHARS: usize = 40;

pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Vi,
    En,
    Both,
}

impl Lang {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::En => "en",
            Self::Both => "both",
        }
    }

    pub const fn wants_vi(self) -> bool {
        matches!(self, Self::Vi | Self::Both)
    }

    pub const fn wants_en(self) -> bool {
        matches!(self, Self::En | Self::Both)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentenceInput {
    pub id: Uuid,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub lang: Lang,
    pub sentences: Vec<SentenceInput>,
}

/// The job input. One to twenty sentences of one to 500 characters, each id once.
pub fn parse_input(value: &Value) -> Result<Input, JobError> {
    let input: Input = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let ids: BTreeSet<Uuid> = input.sentences.iter().map(|s| s.id).collect();
    if !(1..=MAX_SENTENCES).contains(&input.sentences.len())
        || ids.len() != input.sentences.len()
        || input.sentences.iter().any(|sentence| {
            sentence.text.trim().is_empty() || sentence.text.chars().count() > MAX_SENTENCE_CHARS
        })
    {
        return Err(invalid());
    }
    Ok(input)
}

/// What the model must return.
pub fn reply_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "items",
        Shape::array(
            Shape::Object(vec![
                Field::required(
                    "id",
                    Shape::Str {
                        max_len: MAX_ID_CHARS,
                    },
                ),
                Field::optional(
                    "vi",
                    Shape::Str {
                        max_len: MAX_TEXT_CHARS,
                    },
                ),
                Field::optional(
                    "en",
                    Shape::Str {
                        max_len: MAX_TEXT_CHARS,
                    },
                ),
            ]),
            MAX_SENTENCES,
        ),
    )])
}

/// The one text part of the request: the sentences inside marker lines, then the languages.
pub fn user_text(input: &Input) -> String {
    let mut text = String::from("<<<SENTENCES>>>\n");
    for sentence in &input.sentences {
        text.push_str(&format!("[{}] {}\n", sentence.id, plain(&sentence.text)));
    }
    text.push_str("<<<END>>>\nWrite: ");
    let mut languages = Vec::new();
    if input.lang.wants_vi() {
        languages.push("vi");
    }
    if input.lang.wants_en() {
        languages.push("en");
    }
    text.push_str(&languages.join(", "));
    text
}

fn text_of(entry: &Value, field: &str) -> Option<String> {
    entry
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Keeps the items of a reply that passed `reply_shape`: only ids of the input, each once (the
/// first), only the asked fields. A sentence missing an asked field is absent from the items and a
/// `NEEDS_CHECK` warning names it.
pub fn keep_items(input: &Input, reply: &Value) -> (Vec<Value>, Vec<Warning>) {
    let entries = reply
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    for sentence in &input.sentences {
        let wanted = sentence.id.to_string();
        let entry = entries
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(wanted.as_str()));
        let vi = entry.and_then(|e| text_of(e, "vi"));
        let en = entry.and_then(|e| text_of(e, "en"));
        let complete =
            (!input.lang.wants_vi() || vi.is_some()) && (!input.lang.wants_en() || en.is_some());
        if !complete {
            warnings.push(Warning {
                path: format!("items[{wanted}]"),
                code: NEEDS_CHECK.to_owned(),
            });
            continue;
        }
        let mut item = Map::new();
        item.insert("id".to_owned(), json!(sentence.id));
        if let (true, Some(vi)) = (input.lang.wants_vi(), vi) {
            item.insert("vi".to_owned(), Value::String(vi));
        }
        if let (true, Some(en)) = (input.lang.wants_en(), en) {
            item.insert("en".to_owned(), Value::String(en));
        }
        items.push(Value::Object(item));
    }
    (items, warnings)
}

pub fn output_json(input: &Input, items: Vec<Value>) -> Value {
    json!({"lang": input.lang.as_str(), "items": items})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn input(lang: &str) -> Value {
        json!({"lang": lang, "sentences": [
            {"id": id(1), "text": "One."}, {"id": id(2), "text": "Two."}]})
    }

    #[test]
    fn f03_r20_input_is_strict() {
        assert!(parse_input(&input("both")).is_ok());
        assert!(parse_input(&input("fr")).is_err());
        assert!(parse_input(&json!({"lang": "vi", "sentences": []})).is_err());
        let twenty_one: Vec<Value> = (0..21).map(|n| json!({"id": id(n), "text": "x"})).collect();
        assert!(parse_input(&json!({"lang": "vi", "sentences": twenty_one})).is_err());
        let long = "x".repeat(501);
        assert!(
            parse_input(&json!({"lang": "vi", "sentences": [{"id": id(1), "text": long}]}))
                .is_err()
        );
        assert!(
            parse_input(&json!({"lang": "vi", "sentences": [
                {"id": id(1), "text": "a"}, {"id": id(1), "text": "b"}]}))
            .is_err()
        );
        assert!(
            parse_input(&json!({"lang": "vi", "sentences": [{"id": id(1), "text": "a", "x": 1}]}))
                .is_err()
        );
        assert!(
            parse_input(
                &json!({"lang": "vi", "extra": 1, "sentences": [{"id": id(1), "text": "a"}]})
            )
            .is_err()
        );
    }

    #[test]
    fn f10_r11_only_the_asked_fields_are_kept() {
        let asked = parse_input(&input("vi")).unwrap();
        let reply = json!({"items": [
            {"id": id(2), "vi": "Hai", "en": "Two"},
            {"id": id(9), "vi": "x"},
            {"id": id(1), "vi": "Mot"},
            {"id": id(1), "vi": "Again"}]});
        let (items, warnings) = keep_items(&asked, &reply);
        assert_eq!(
            items,
            vec![
                json!({"id": id(1), "vi": "Mot"}),
                json!({"id": id(2), "vi": "Hai"})
            ]
        );
        assert!(warnings.is_empty());
        assert!(user_text(&asked).ends_with("Write: vi"));
        let both = parse_input(&input("both")).unwrap();
        let (items, warnings) = keep_items(&both, &reply);
        assert_eq!(items.len(), 1);
        assert_eq!(warnings[0].path, format!("items[{}]", id(1)));
        assert!(user_text(&both).ends_with("Write: vi, en"));
    }
}
