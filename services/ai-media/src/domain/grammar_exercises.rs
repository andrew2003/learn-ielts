//! `grammar.exercises`: grammar exercises for one topic. A model writes them, the code checks
//! their format, a second model solves them blind, and only the items that pass every check are
//! returned and kept in the shared pool. This file holds the rules with no network and no
//! database. The text of an item, and the rule text of the lesson, are never logged.

use std::collections::{BTreeMap, HashSet};

use common::taxonomy::{ErrorCode, ErrorCodeGroup};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use super::answer_match::{canonical, same_answers};
use super::codes::{JobCode, JobError};
use super::exercise_hash::{HashInput, exercise_hash};
use super::shape::{Field, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "grammar.exercises";
pub const SCHEMA: &str = "grammar_exercises@1";
pub const MAX_COUNT: usize = 20;
pub const MAX_AVOID: usize = 300;
/// Most items the writer is asked for in one call.
pub const MAX_ASKED: usize = 25;
/// Most items of one topic in the shared pool.
pub const POOL_CAP: i64 = 500;
const MAX_TITLE_CHARS: usize = 120;
const MAX_RULE_CHARS: usize = 1500;
const MAX_CODES: usize = 6;
const MAX_TEXT_CHARS: usize = 400;
const MAX_NOTE_CHARS: usize = 300;
const MAX_CHOICE_CHARS: usize = 300;
const MAX_ACCEPTED: usize = 8;
const MAX_PIECES: usize = 12;
const MAX_GAP_WORDS: usize = 5;
const GAP: &str = "___";
const LONG_INSTRUCTION_CHARS: usize = 30;
/// More items than this in one reply are refused as a wrong shape.
const MAX_REPLY_ITEMS: usize = 40;

/// The kinds that have a key. `own_sentence` is a task to write, not an exercise.
pub const EXERCISE_KINDS: [&str; 7] = [
    "choose_answer",
    "fill_blank",
    "verb_form",
    "fix_error",
    "reorder",
    "combine",
    "rewrite",
];
const OWN_SENTENCE: &str = "own_sentence";

pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

/// Whether a kind may be written for a code. A `reorder` or `combine` item gives away the form it
/// claims to test (the pieces or the source sentences already hold it), so a right answer would
/// say nothing about most codes: they only serve the codes about word order and joining.
pub fn kind_allowed_for(kind: &str, code: ErrorCode) -> bool {
    match kind {
        "choose_answer" | "fill_blank" | "verb_form" | "fix_error" | "rewrite" => true,
        "reorder" => code.group() == ErrorCodeGroup::WordOrder,
        "combine" => matches!(
            code.group(),
            ErrorCodeGroup::Clause | ErrorCodeGroup::Conjunction
        ),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DropCode {
    BadItem,
    KindNotAllowed,
    UnknownCode,
    Format,
    Duplicate,
    SolverDisagrees,
    OffTarget,
    PoolFull,
}

impl DropCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadItem => "BAD_ITEM",
            Self::KindNotAllowed => "KIND_NOT_ALLOWED",
            Self::UnknownCode => "UNKNOWN_CODE",
            Self::Format => "FORMAT",
            Self::Duplicate => "DUPLICATE",
            Self::SolverDisagrees => "SOLVER_DISAGREES",
            Self::OffTarget => "OFF_TARGET",
            Self::PoolFull => "POOL_FULL",
        }
    }
}

/// How many items were dropped under each code.
#[derive(Debug, Default, Clone)]
pub struct Tally(BTreeMap<DropCode, usize>);

impl Tally {
    pub fn add(&mut self, reason: DropCode) {
        *self.0.entry(reason).or_default() += 1;
    }

    pub fn count(&self, reason: DropCode) -> usize {
        self.0.get(&reason).copied().unwrap_or(0)
    }

    pub fn to_json(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|(reason, count)| json!({"code": reason.as_str(), "count": count}))
                .collect(),
        )
    }
}

/// The input of a job, after the checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub topic_code: String,
    pub level: u8,
    pub title_en: String,
    pub codes: Vec<ErrorCode>,
    pub rule_en: String,
    /// The kinds that may be written, in the order of [`EXERCISE_KINDS`].
    pub kinds: Vec<&'static str>,
    pub count: usize,
    pub avoid: HashSet<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInput {
    topic_code: String,
    level: i64,
    title_en: String,
    error_codes: Vec<String>,
    rule_en: String,
    #[serde(default)]
    kinds: Option<Vec<String>>,
    count: i64,
    #[serde(default)]
    avoid: Vec<String>,
}

fn fits(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max
}

pub fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The level digit of `GR-<level>-<nn>`.
pub fn topic_level(code: &str) -> Option<u8> {
    let bytes = code.as_bytes();
    let shape_ok = bytes.len() == 7
        && code.starts_with("GR-")
        && bytes[4] == b'-'
        && bytes[5].is_ascii_digit()
        && bytes[6].is_ascii_digit();
    let level = bytes
        .get(3)
        .copied()
        .filter(|b| (b'1'..=b'4').contains(b))?;
    shape_ok.then(|| level - b'0')
}

/// Parses a list of `ABC-NN` codes: valid, not `OTH-00`, no repeats.
pub fn parse_codes(codes: &[String]) -> Option<Vec<ErrorCode>> {
    if !(1..=MAX_CODES).contains(&codes.len()) {
        return None;
    }
    let mut parsed: Vec<ErrorCode> = Vec::new();
    for code in codes {
        let parsed_code = ErrorCode::parse(code).filter(|c| *c != ErrorCode::FALLBACK)?;
        if !parsed.contains(&parsed_code) {
            parsed.push(parsed_code);
        }
    }
    Some(parsed)
}

pub fn parse_input(value: &Value) -> Result<Request, JobError> {
    let raw: RawInput = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let digit = topic_level(&raw.topic_code).ok_or_else(invalid)?;
    if i64::from(digit) != raw.level
        || !fits(&raw.title_en, MAX_TITLE_CHARS)
        || !fits(&raw.rule_en, MAX_RULE_CHARS)
    {
        return Err(invalid());
    }
    let count = usize::try_from(raw.count)
        .ok()
        .filter(|n| (1..=MAX_COUNT).contains(n))
        .ok_or_else(invalid)?;
    let codes = parse_codes(&raw.error_codes).ok_or_else(invalid)?;
    if raw.avoid.len() > MAX_AVOID || !raw.avoid.iter().all(|hash| is_hash(hash)) {
        return Err(invalid());
    }
    let wanted: Option<Vec<&str>> = match &raw.kinds {
        None => None,
        Some(kinds) => {
            let mut found = Vec::new();
            for kind in kinds {
                found.push(
                    EXERCISE_KINDS
                        .iter()
                        .copied()
                        .find(|name| name == kind)
                        .ok_or_else(invalid)?,
                );
            }
            Some(found)
        }
    };
    let kinds: Vec<&'static str> = EXERCISE_KINDS
        .iter()
        .copied()
        .filter(|kind| wanted.as_ref().is_none_or(|list| list.contains(kind)))
        .filter(|kind| codes.iter().any(|code| kind_allowed_for(kind, *code)))
        .collect();
    if kinds.is_empty() {
        return Err(invalid());
    }
    Ok(Request {
        topic_code: raw.topic_code,
        level: digit,
        title_en: raw.title_en.trim().to_owned(),
        codes,
        rule_en: raw.rule_en.trim().to_owned(),
        kinds,
        count,
        avoid: raw.avoid.into_iter().collect(),
    })
}

/// How many items the writer is asked for: the shortfall and a quarter more, rounded up.
pub fn asked_for(shortfall: usize) -> usize {
    (shortfall * 5).div_ceil(4).min(MAX_ASKED)
}

pub fn writer_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "items",
        Shape::array(Shape::Any, MAX_REPLY_ITEMS),
    )])
}

/// The one text part of the write request. Everything that came from the lesson is inside marker
/// lines and has its own markers broken up.
pub fn writer_text(request: &Request, asked: usize) -> String {
    let mut text = format!(
        "<<<TOPIC>>>\n{} (level {}): {}\n<<<RULE>>>\n{}\n<<<END>>>\n",
        request.topic_code,
        request.level,
        plain(&request.title_en),
        plain(&request.rule_en)
    );
    text.push_str("Error codes and the kinds allowed for each:\n");
    for code in &request.codes {
        let kinds: Vec<&str> = request
            .kinds
            .iter()
            .copied()
            .filter(|kind| kind_allowed_for(kind, *code))
            .collect();
        text.push_str(&format!("{code}: {}\n", kinds.join(", ")));
    }
    text.push_str(&format!("Count: {asked}"));
    text
}

#[derive(Debug, Deserialize)]
struct RawText {
    vi: String,
    en: String,
}

#[derive(Debug, Deserialize)]
struct RawItem {
    kind: String,
    instruction: RawText,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    pieces: Vec<String>,
    accepted: Vec<String>,
    #[serde(default)]
    distractors: Vec<String>,
    explanation: RawText,
    error_code: String,
}

/// An item that passed the format rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: String,
    pub instruction_vi: String,
    pub instruction_en: String,
    pub text: Option<String>,
    pub options: Vec<String>,
    pub pieces: Vec<String>,
    pub accepted: Vec<String>,
    pub distractors: Vec<String>,
    pub explanation_vi: String,
    pub explanation_en: String,
    pub error_code: ErrorCode,
    pub hash: String,
}

impl Item {
    /// The item as stored in the pool and returned (without `source`).
    pub fn to_value(&self) -> Value {
        json!({
            "kind": self.kind,
            "instruction": {"vi": self.instruction_vi, "en": self.instruction_en},
            "text": self.text,
            "options": self.options,
            "pieces": self.pieces,
            "accepted": self.accepted,
            "distractors": self.distractors,
            "explanation": {"vi": self.explanation_vi, "en": self.explanation_en},
            "error_code": self.error_code.to_string(),
            "hash": self.hash,
            "origin": "ai_generated",
            "ai": true,
        })
    }
}

fn clean(text: &str) -> String {
    text.nfc().collect::<String>().trim().to_owned()
}

fn has_control(text: &str, allow_newline: bool) -> bool {
    text.chars()
        .any(|c| c.is_control() && !(allow_newline && c == '\n'))
}

/// Words of a sentence for comparing a reorder answer with its pieces: no case, no edge marks.
fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// `true` when `answer` uses every piece exactly once, in some order, and nothing else.
pub fn uses_exactly(answer: &str, pieces: &[String]) -> bool {
    let piece_words: Vec<Vec<String>> = pieces.iter().map(|piece| words_of(piece)).collect();
    if piece_words.is_empty() || piece_words.iter().any(Vec::is_empty) {
        return false;
    }
    let mut used = vec![false; piece_words.len()];
    arranges(&words_of(answer), &piece_words, &mut used)
}

fn arranges(rest: &[String], pieces: &[Vec<String>], used: &mut [bool]) -> bool {
    if used.iter().all(|taken| *taken) {
        return rest.is_empty();
    }
    for (index, piece) in pieces.iter().enumerate() {
        if used[index] || !rest.starts_with(piece) {
            continue;
        }
        used[index] = true;
        let found = arranges(&rest[piece.len()..], pieces, used);
        used[index] = false;
        if found {
            return true;
        }
    }
    false
}

/// A run of three or more underscores is the gap; it is written back as exactly `___`. Returns
/// the text and how many gaps it has.
fn normalise_gaps(text: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    let mut gaps = 0usize;
    let flush = |out: &mut String, run: &mut usize, gaps: &mut usize| {
        match *run {
            0 => {}
            1 | 2 => out.push_str(&"_".repeat(*run)),
            _ => {
                out.push_str(GAP);
                *gaps += 1;
            }
        }
        *run = 0;
    };
    for c in text.chars() {
        if c == '_' {
            run += 1;
        } else {
            flush(&mut out, &mut run, &mut gaps);
            out.push(c);
        }
    }
    flush(&mut out, &mut run, &mut gaps);
    (out, gaps)
}

fn unique_by_canonical(items: &[String]) -> bool {
    let mut seen = HashSet::new();
    items.iter().all(|item| seen.insert(canonical(item)))
}

fn all_fit(items: &[String], max: usize) -> bool {
    items
        .iter()
        .all(|item| !item.is_empty() && item.chars().count() <= max && !has_control(item, false))
}

fn sorted_canonical(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut list: Vec<String> = items.collect();
    list.sort();
    list
}

/// Checks one item of the writer's reply against the request.
pub fn check_item(value: &Value, request: &Request) -> Result<Item, DropCode> {
    let raw: RawItem = serde_json::from_value(value.clone()).map_err(|_| DropCode::BadItem)?;
    if raw.kind != OWN_SENTENCE && !EXERCISE_KINDS.contains(&raw.kind.as_str()) {
        return Err(DropCode::BadItem);
    }
    let code = ErrorCode::parse(raw.error_code.trim())
        .filter(|code| request.codes.contains(code))
        .ok_or(DropCode::UnknownCode)?;
    let kind = raw.kind.as_str();
    if !request.kinds.contains(&kind) || !kind_allowed_for(kind, code) {
        return Err(DropCode::KindNotAllowed);
    }
    build_item(&raw, code).ok_or(DropCode::Format)
}

fn build_item(raw: &RawItem, error_code: ErrorCode) -> Option<Item> {
    let kind = raw.kind.as_str();
    let instruction_vi = clean(&raw.instruction.vi);
    let instruction_en = clean(&raw.instruction.en);
    let explanation_vi = clean(&raw.explanation.vi);
    let explanation_en = clean(&raw.explanation.en);
    for note in [
        &instruction_vi,
        &instruction_en,
        &explanation_vi,
        &explanation_en,
    ] {
        if note.is_empty() || note.chars().count() > MAX_NOTE_CHARS || has_control(note, false) {
            return None;
        }
    }
    let mut text = raw
        .text
        .as_deref()
        .map(clean)
        .filter(|text| !text.is_empty());
    if let Some(found) = &text
        && (found.chars().count() > MAX_TEXT_CHARS || has_control(found, kind == "combine"))
    {
        return None;
    }
    let options: Vec<String> = raw.options.iter().map(|item| clean(item)).collect();
    let pieces: Vec<String> = raw.pieces.iter().map(|item| clean(item)).collect();
    let distractors: Vec<String> = raw.distractors.iter().map(|item| clean(item)).collect();
    let mut accepted: Vec<String> = raw.accepted.iter().map(|item| clean(item)).collect();
    if !(1..=MAX_ACCEPTED).contains(&accepted.len())
        || !all_fit(&accepted, MAX_TEXT_CHARS)
        || !all_fit(&options, MAX_CHOICE_CHARS)
        || !all_fit(&pieces, MAX_CHOICE_CHARS)
        || !all_fit(&distractors, MAX_CHOICE_CHARS)
    {
        return None;
    }
    let mut seen = HashSet::new();
    accepted.retain(|answer| seen.insert(canonical(answer)));
    let answers: HashSet<String> = accepted.iter().map(|answer| canonical(answer)).collect();
    if distractors
        .iter()
        .any(|distractor| answers.contains(&canonical(distractor)))
    {
        return None;
    }
    if kind != "choose_answer" && !options.is_empty() || kind != "reorder" && !pieces.is_empty() {
        return None;
    }
    match kind {
        "choose_answer" => {
            let mut all: Vec<String> = accepted.iter().chain(distractors.iter()).cloned().collect();
            let options_ok = (3..=5).contains(&options.len())
                && unique_by_canonical(&options)
                && accepted.len() == 1
                && sorted_canonical(options.iter().map(|o| canonical(o)))
                    == sorted_canonical(all.drain(..).map(|o| canonical(&o)));
            if !options_ok || text.is_none() {
                return None;
            }
        }
        "fill_blank" | "verb_form" => {
            let (fixed, gaps) = normalise_gaps(text.as_deref()?);
            if gaps != 1
                || accepted
                    .iter()
                    .any(|a| a.contains('_') || a.split_whitespace().count() > MAX_GAP_WORDS)
            {
                return None;
            }
            text = Some(fixed);
        }
        "fix_error" => {
            let sentence = canonical(text.as_deref()?);
            if answers.contains(&sentence) {
                return None;
            }
        }
        "reorder" => {
            if !(2..=MAX_PIECES).contains(&pieces.len())
                || !accepted.iter().all(|answer| uses_exactly(answer, &pieces))
            {
                return None;
            }
            text = None;
        }
        "combine" | "rewrite" => {
            if text.is_none() && instruction_en.chars().count() < LONG_INSTRUCTION_CHARS {
                return None;
            }
        }
        _ => return None,
    }
    let hash = exercise_hash(&HashInput {
        kind,
        instruction_en: &instruction_en,
        text: text.as_deref(),
        options: &options,
        pieces: &pieces,
        accepted: &accepted,
    });
    Some(Item {
        kind: kind.to_owned(),
        instruction_vi,
        instruction_en,
        text,
        options,
        pieces,
        accepted,
        distractors,
        explanation_vi,
        explanation_en,
        error_code,
        hash,
    })
}

/// A seeded shuffle: the same item always gives the same order, so a retry asks the same thing.
fn shuffled(items: &[String], seed: &str, label: &str) -> Vec<String> {
    let mut out = items.to_vec();
    let digest = Sha256::digest(format!("{seed}:{label}").as_bytes());
    for index in (1..out.len()).rev() {
        let pick = usize::from(digest[index % digest.len()]) % (index + 1);
        out.swap(index, pick);
    }
    out
}

pub fn solver_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "answers",
        Shape::array(
            Shape::Object(vec![
                Field::required("id", Shape::Str { max_len: 20 }),
                Field::required("answers", Shape::array(Shape::Str { max_len: 400 }, 12)),
                Field::required("tests_code", Shape::Bool),
            ]),
            MAX_REPLY_ITEMS,
        ),
    )])
}

/// What the solver sees of the items: no answers, no wrong choices, no explanation, and options
/// and pieces in an order that does not give the key away.
pub fn solver_text(request: &Request, items: &[Item]) -> String {
    let shown: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let options = shuffled(&item.options, &item.hash, "options");
            let pieces = shuffled(&item.pieces, &item.hash, "pieces");
            let text = if item.kind == "reorder" {
                Some(pieces.join(" / "))
            } else {
                item.text.clone()
            };
            let mut map = Map::new();
            map.insert("id".into(), json!((index + 1).to_string()));
            map.insert("kind".into(), json!(item.kind));
            map.insert("error_code".into(), json!(item.error_code.to_string()));
            map.insert("instruction".into(), json!(item.instruction_en));
            map.insert("text".into(), json!(text));
            map.insert("options".into(), json!(options));
            map.insert("pieces".into(), json!(pieces));
            Value::Object(map)
        })
        .collect();
    format!(
        "<<<TOPIC>>>\n{}: {}\n<<<EXERCISES>>>\n{}\n<<<END>>>",
        request.topic_code,
        plain(&request.title_en),
        plain(&Value::Array(shown).to_string())
    )
}

#[derive(Debug, Deserialize)]
struct SolverEntry {
    id: String,
    answers: Vec<String>,
    tests_code: bool,
}

/// A missing or extra comma is not a disagreement, except in a punctuation item where the
/// comma is what is tested.
fn solver_agrees(given: &[String], item: &Item) -> bool {
    if item.error_code.group() == ErrorCodeGroup::Punctuation {
        return same_answers(given, &item.accepted);
    }
    let without = |list: &[String]| -> Vec<String> {
        list.iter().map(|answer| answer.replace(',', " ")).collect()
    };
    same_answers(&without(given), &without(&item.accepted))
}

/// The solver's verdict on each item, by position: `Ok` when it agrees with the key and says the
/// item tests its code.
pub fn judge(items: &[Item], reply: &Value) -> Vec<Result<(), DropCode>> {
    let entries: Vec<SolverEntry> = reply
        .get("answers")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| serde_json::from_value(entry.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let id = (index + 1).to_string();
            let Some(entry) = entries.iter().find(|entry| entry.id == id) else {
                return Err(DropCode::SolverDisagrees);
            };
            let given: Vec<String> = entry
                .answers
                .iter()
                .map(|answer| answer.trim().to_owned())
                .filter(|answer| !answer.is_empty())
                .collect();
            if !solver_agrees(&given, item) {
                Err(DropCode::SolverDisagrees)
            } else if !entry.tests_code {
                Err(DropCode::OffTarget)
            } else {
                Ok(())
            }
        })
        .collect()
}

/// The output of a job.
pub fn output_json(items: Vec<Value>, tally: &Tally, checks: &Checks) -> Value {
    json!({
        "items": items,
        "dropped": tally.to_json(),
        "checks": {
            "asked": checks.asked,
            "kept": checks.kept,
            "pool_used": checks.pool_used,
            "solved_by": if checks.solved { "second_model" } else { "none" },
        },
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Checks {
    pub asked: usize,
    pub kept: usize,
    pub pool_used: usize,
    pub solved: bool,
}

/// A pool row as an output item.
pub fn pool_item(content: &Value) -> Option<Value> {
    let mut map = content.as_object()?.clone();
    map.insert("source".into(), json!("pool"));
    map.insert("ai".into(), json!(true));
    map.insert("origin".into(), json!("ai_generated"));
    Some(Value::Object(map))
}

/// A new item as an output item.
pub fn new_item(item: &Item) -> Value {
    let mut value = item.to_value();
    if let Some(map) = value.as_object_mut() {
        map.insert("source".into(), json!("new"));
    }
    value
}

/// The hash of the stored pool item, for the duplicate check.
pub fn value_hash(value: &Value) -> Option<&str> {
    value.get("hash").and_then(Value::as_str)
}
