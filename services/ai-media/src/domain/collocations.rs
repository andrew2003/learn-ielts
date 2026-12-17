//! `vocab.collocations`: one call that finds word combinations in the sentences of a lesson. This
//! file holds the rules with no network. A phrase is kept only when its words are really in the
//! sentence it names; no sentence written by the model is ever used. Sentences, phrases and
//! meanings are never logged and never put in an event.

use std::collections::{BTreeMap, BTreeSet};

use common::phrase::{phrase_in_sentence, words};
use common::taxonomy::Topic;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::codes::{JobCode, JobError};
use super::output::{NEEDS_CHECK, Warning};
use super::shape::{Field, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "vocab.collocations";
pub const SCHEMA: &str = "collocations@1";
pub const MAX_SENTENCES: usize = 100;
pub const MAX_SENTENCE_CHARS: usize = 500;
pub const MAX_TOTAL_CHARS: usize = 20_000;
pub const MAX_KEPT: usize = 30;
const MAX_REPLY_ITEMS: usize = 200;
const PHRASE_WORDS: std::ops::RangeInclusive<usize> = 2..=6;
const MAX_PHRASE_CHARS: usize = 100;
const MAX_MEANING_CHARS: usize = 500;
const MAX_PAIRING_CHARS: usize = 100;

const PATTERNS: [&str; 6] = [
    "verb_noun",
    "adj_noun",
    "noun_noun",
    "adv_adj",
    "verb_prep",
    "adj_or_noun_prep",
];
const L1_VALUES: [&str; 3] = ["same", "different", "unknown"];
const REGISTERS: [&str; 3] = ["formal", "neutral", "informal"];
pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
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
    pub sentences: Vec<SentenceInput>,
}

/// The job input: up to a hundred sentences, each id once, 20 000 characters in all.
pub fn parse_input(value: &Value) -> Result<Input, JobError> {
    let input: Input = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let ids: BTreeSet<Uuid> = input.sentences.iter().map(|s| s.id).collect();
    let lengths = || input.sentences.iter().map(|s| s.text.chars().count());
    if !(1..=MAX_SENTENCES).contains(&input.sentences.len())
        || ids.len() != input.sentences.len()
        || input.sentences.iter().any(|s| s.text.trim().is_empty())
        || lengths().any(|length| length > MAX_SENTENCE_CHARS)
        || lengths().sum::<usize>() > MAX_TOTAL_CHARS
    {
        return Err(invalid());
    }
    Ok(input)
}

/// What the model must return. Each item is checked in [`keep_items`], so that one bad item is
/// counted and does not lose the others.
pub fn reply_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "items",
        Shape::array(Shape::Any, MAX_REPLY_ITEMS),
    )])
}

/// The one text part of the request: the sentences inside marker lines.
pub fn user_text(input: &Input) -> String {
    let mut text = String::from("<<<SENTENCES>>>\n");
    for sentence in &input.sentences {
        text.push_str(&format!("[{}] {}\n", sentence.id, plain(&sentence.text)));
    }
    text.push_str("<<<END>>>");
    text
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DropCode {
    BadItem,
    UnknownPattern,
    NoEvidence,
    NotInSentence,
    Duplicate,
}

impl DropCode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::BadItem => "BAD_ITEM",
            Self::UnknownPattern => "UNKNOWN_PATTERN",
            Self::NoEvidence => "NO_EVIDENCE",
            Self::NotInSentence => "NOT_IN_SENTENCE",
            Self::Duplicate => "DUPLICATE",
        }
    }
}

fn text_of<'a>(entry: &'a Value, field: &str) -> Option<&'a str> {
    entry
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// A phrase that may be shown as it is: nothing in it that [`words`] would skip over.
fn plain_phrase(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || "'-\u{2019}".contains(c))
}

/// One item without its `needs_check`, or why it is dropped, and the words that identify it.
fn keep_one(
    input: &Input,
    entry: &Value,
    seen: &BTreeSet<String>,
) -> Result<(Map<String, Value>, String), DropCode> {
    let (Some(phrase), Some(pattern), Some(sentence_id)) = (
        text_of(entry, "phrase"),
        text_of(entry, "pattern"),
        text_of(entry, "sentence_id"),
    ) else {
        return Err(DropCode::BadItem);
    };
    let phrase = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    let tokens = words(&phrase);
    if !plain_phrase(&phrase)
        || phrase.chars().count() > MAX_PHRASE_CHARS
        || !PHRASE_WORDS.contains(&tokens.len())
    {
        return Err(DropCode::BadItem);
    }
    if !PATTERNS.contains(&pattern) {
        return Err(DropCode::UnknownPattern);
    }
    let sentence = input
        .sentences
        .iter()
        .find(|sentence| sentence.id.to_string() == sentence_id)
        .ok_or(DropCode::NoEvidence)?;
    if !phrase_in_sentence(&phrase, &sentence.text) {
        return Err(DropCode::NotInSentence);
    }
    let key = tokens.join(" ");
    if seen.contains(&key) {
        return Err(DropCode::Duplicate);
    }

    let l1 = text_of(entry, "l1_match")
        .filter(|value| L1_VALUES.contains(value))
        .unwrap_or("unknown");
    let meaning = text_of(entry, "meaning_vi")
        .filter(|text| text.chars().count() <= MAX_MEANING_CHARS)
        .unwrap_or("");
    let mut item = Map::new();
    item.insert("phrase".to_owned(), json!(phrase));
    item.insert("pattern".to_owned(), json!(pattern));
    item.insert("sentence_id".to_owned(), json!(sentence.id));
    item.insert("l1_match".to_owned(), json!(l1));
    item.insert("meaning_vi".to_owned(), json!(meaning));
    if let Some(register) = text_of(entry, "register").filter(|value| REGISTERS.contains(value)) {
        item.insert("register".to_owned(), json!(register));
    }
    if let Some(topic) = text_of(entry, "topic").and_then(Topic::parse) {
        item.insert("topic".to_owned(), json!(topic.as_str()));
    }
    if let Some(wrong) =
        text_of(entry, "wrong_pairing").filter(|text| text.chars().count() <= MAX_PAIRING_CHARS)
    {
        item.insert("wrong_pairing".to_owned(), json!(wrong));
    }
    Ok((item, key))
}

/// The output of a reply that passed `reply_shape`: at most thirty items with evidence, in reply
/// order, and how many were dropped under each code.
pub fn keep_items(input: &Input, reply: &Value, min_confidence: f64) -> (Value, Vec<Warning>) {
    let entries = reply
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut items: Vec<Value> = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = BTreeSet::new();
    let mut dropped: BTreeMap<DropCode, usize> = BTreeMap::new();
    for entry in entries {
        if items.len() == MAX_KEPT {
            break;
        }
        match keep_one(input, entry, &seen) {
            Err(reason) => *dropped.entry(reason).or_default() += 1,
            Ok((mut item, key)) => {
                let sure = entry
                    .get("confidence")
                    .and_then(Value::as_f64)
                    .is_some_and(|c| (min_confidence..=1.0).contains(&c))
                    && item.get("meaning_vi").and_then(Value::as_str) != Some("");
                if !sure {
                    warnings.push(Warning {
                        path: format!("items[{}]", items.len()),
                        code: NEEDS_CHECK.to_owned(),
                    });
                }
                item.insert("needs_check".to_owned(), json!(!sure));
                seen.insert(key);
                items.push(Value::Object(item));
            }
        }
    }
    let dropped: Vec<Value> = dropped
        .into_iter()
        .map(|(code, count)| json!({"code": code.as_str(), "count": count}))
        .collect();
    (json!({"items": items, "dropped": dropped}), warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f07_r28_words_and_endings_are_matched() {
        for (phrase, sentence) in [
            ("take a decision", "She took the decision."),
            ("make progress", "They are making good progress."),
            ("stop smoking", "He stopped smoking."),
            ("carry a bag", "She carried two bags."),
            ("children's book", "A children\u{2019}s book."),
        ] {
            assert!(phrase_in_sentence(phrase, sentence), "{phrase}");
        }
        assert!(!phrase_in_sentence("the a", "The a."));
        assert!(!phrase_in_sentence("very very", "It is very good."));
        assert!(!phrase_in_sentence("heavy rain", "Heavy traffic."));
        assert_eq!(words("'quoted' don't"), ["quoted", "don't"]);
    }
}
