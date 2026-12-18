//! The contract of a grammar content folder: `error-codes.json`, `topic-map.json`,
//! `topics/<code>.json` and `reviews/<code>-v<n>.json`. The checks read a file into a JSON value
//! and walk it by hand, so every problem is collected with its place and its line. Nothing here
//! touches the disk or the database.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use common::taxonomy::ErrorCode;
use serde_json::{Map, Value, json};

use super::exercise_hash::{HashInput, exercise_hash, normalise as hash_normalise};
use super::line_map::LineMap;
use super::{ExerciseKind, Origin};

pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
pub const MAX_LESSON_FILES: usize = 200;
pub const MAX_TOPICS: usize = 80;
const MAX_TOPICS_PER_LEVEL: usize = 20;
const MAX_TITLE_CHARS: usize = 120;
const MAX_RULE_WORDS: usize = 120;
const MIN_EXERCISES: usize = 12;
const MIN_KINDS: usize = 3;
const MIN_MISTAKES: usize = 2;
const LESSON_BYTES: usize = 65_536;
const EXERCISE_BYTES: usize = 16_384;
const RECORD_BYTES: usize = 32_768;

const LESSON_FIELDS: &[&str] = &[
    "code",
    "level",
    "title",
    "error_codes",
    "prerequisites",
    "version",
    "origin",
    "reviewer",
    "examples",
    "rule",
    "common_mistakes",
    "exercises",
    "use_task",
    "sources",
];
const EXERCISE_FIELDS: &[&str] = &[
    "id",
    "kind",
    "instruction",
    "text",
    "options",
    "pieces",
    "accepted",
    "distractors",
    "explanation",
    "error_code",
];
const KINDS: &[ExerciseKind] = &[
    ExerciseKind::ChooseAnswer,
    ExerciseKind::FillBlank,
    ExerciseKind::VerbForm,
    ExerciseKind::FixError,
    ExerciseKind::Reorder,
    ExerciseKind::Combine,
    ExerciseKind::Rewrite,
];

/// One thing wrong in one file. Printed as `file:line: place: message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub line: usize,
    /// Set for a JSON syntax error only.
    pub column: Option<usize>,
    pub place: String,
    pub message: String,
}

impl Problem {
    pub fn whole_file(file: &str, message: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            line: 1,
            column: None,
            place: "(file)".to_owned(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.column {
            Some(column) => write!(
                f,
                "{}:{}:{}: {}",
                self.file, self.line, column, self.message
            ),
            None => write!(
                f,
                "{}:{}: {}: {}",
                self.file, self.line, self.place, self.message
            ),
        }
    }
}

/// Reads one file's text as JSON, or says where it stops being JSON.
pub fn parse(file: &str, text: &str) -> Result<(Value, LineMap), Problem> {
    match serde_json::from_str::<Value>(text) {
        Ok(value) => Ok((value, LineMap::new(text))),
        Err(error) => Err(Problem {
            file: file.to_owned(),
            line: error.line().max(1),
            column: Some(error.column().max(1)),
            place: String::new(),
            message: format!("not valid JSON: {error}"),
        }),
    }
}

/// How large the database counts a JSON value (`octet_length(jsonb::text)`).
pub fn stored_size(value: &Value) -> usize {
    match value {
        Value::Object(map) => {
            2 + map
                .iter()
                .map(|(key, item)| string_len(key) + 2 + stored_size(item))
                .sum::<usize>()
                + 2 * map.len().saturating_sub(1)
        }
        Value::Array(items) => {
            2 + items.iter().map(stored_size).sum::<usize>() + 2 * items.len().saturating_sub(1)
        }
        Value::String(text) => string_len(text),
        other => other.to_string().len(),
    }
}

fn string_len(text: &str) -> usize {
    serde_json::to_string(text).map_or(0, |quoted| quoted.len())
}

fn at(place: &str, key: &str) -> String {
    if place.is_empty() {
        key.to_owned()
    } else {
        format!("{place}.{key}")
    }
}

/// Whitespace, case, quote shape and trailing marks do not make two answers different.
pub fn normalise(text: &str) -> String {
    let collapsed = hash_normalise(text);
    collapsed
        .trim_end_matches(['.', '!', '?', ' '])
        .trim()
        .to_owned()
}

fn words(text: &str) -> Vec<String> {
    normalise(text)
        .split_whitespace()
        .map(|word| word.trim_matches(['.', ',', ';', ':', '!', '?']).to_owned())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether the words of `answer` are all the pieces, each used once, in some order.
fn uses_exactly(answer: &str, pieces: &[&str]) -> bool {
    let pieces: Vec<Vec<String>> = pieces.iter().map(|piece| words(piece)).collect();
    let mut budget = 200_000_usize;
    fn matches(rest: &[String], unused: &[Vec<String>], budget: &mut usize) -> bool {
        if unused.is_empty() {
            return rest.is_empty();
        }
        let mut tried: Vec<&Vec<String>> = Vec::new();
        for (index, piece) in unused.iter().enumerate() {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            if piece.is_empty() || tried.contains(&piece) || !rest.starts_with(piece) {
                continue;
            }
            tried.push(piece);
            let mut others = unused.to_vec();
            others.remove(index);
            if matches(&rest[piece.len()..], &others, budget) {
                return true;
            }
        }
        false
    }
    matches(&words(answer), &pieces, &mut budget)
}

/// The source sentences of a `combine` exercise, cut after `.`, `!` and `?` followed by space.
pub fn sentences(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        current.push(ch);
        if matches!(ch, '.' | '!' | '?') && chars.peek().is_some_and(|next| next.is_whitespace()) {
            found.push(current.trim().to_owned());
            current.clear();
        }
    }
    found.push(current.trim().to_owned());
    found.retain(|sentence| !sentence.is_empty());
    found
}

struct Check<'a> {
    file: &'a str,
    lines: &'a LineMap,
    problems: Vec<Problem>,
}

impl<'a> Check<'a> {
    fn new(file: &'a str, lines: &'a LineMap) -> Self {
        Self {
            file,
            lines,
            problems: Vec::new(),
        }
    }

    fn add(&mut self, place: &str, message: impl Into<String>) {
        self.problems.push(Problem {
            file: self.file.to_owned(),
            line: self.lines.line(place),
            column: None,
            place: place.to_owned(),
            message: message.into(),
        });
    }

    fn require(&mut self, condition: bool, place: &str, message: &str) -> bool {
        if !condition {
            self.add(place, message);
        }
        condition
    }

    /// An object with exactly these fields. Missing fields and unknown fields are problems;
    /// the object comes back only when nothing is missing.
    fn object<'v>(
        &mut self,
        value: &'v Value,
        place: &str,
        fields: &[&str],
    ) -> Option<&'v Map<String, Value>> {
        let Some(map) = value.as_object() else {
            self.add(place, "must be an object");
            return None;
        };
        let mut complete = true;
        for field in fields {
            if !map.contains_key(*field) {
                self.add(&at(place, field), "is missing");
                complete = false;
            }
        }
        for key in map.keys() {
            if !fields.contains(&key.as_str()) {
                self.add(&at(place, key), "unknown field");
            }
        }
        complete.then_some(map)
    }

    fn string<'v>(&mut self, value: &'v Value, place: &str) -> Option<&'v str> {
        let text = value.as_str();
        if text.is_none() {
            self.add(place, "must be a string");
        }
        text
    }

    fn text<'v>(&mut self, value: &'v Value, place: &str) -> Option<&'v str> {
        let text = self.string(value, place)?;
        if text.trim().is_empty() {
            self.add(place, "must not be empty");
            return None;
        }
        Some(text)
    }

    fn both<'v>(&mut self, value: &'v Value, place: &str) -> Option<(&'v str, &'v str)> {
        let map = self.object(value, place, &["vi", "en"])?;
        let vi = self.text(&map["vi"], &at(place, "vi"));
        let en = self.text(&map["en"], &at(place, "en"));
        Some((vi?, en?))
    }

    fn array<'v>(&mut self, value: &'v Value, place: &str) -> Option<&'v Vec<Value>> {
        let items = value.as_array();
        if items.is_none() {
            self.add(place, "must be a list");
        }
        items
    }

    fn strings<'v>(&mut self, value: &'v Value, place: &str) -> Option<Vec<&'v str>> {
        let items = self.array(value, place)?;
        let mut found = Vec::new();
        let mut valid = true;
        for (index, item) in items.iter().enumerate() {
            match self.text(item, &format!("{place}[{index}]")) {
                Some(text) => found.push(text),
                None => valid = false,
            }
        }
        valid.then_some(found)
    }

    fn no_nul(&mut self, value: &Value, place: &str) {
        match value {
            Value::String(text) if text.contains('\0') => {
                self.add(place, "must not contain a NUL character");
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.no_nul(item, &format!("{place}[{index}]"));
                }
            }
            Value::Object(map) => {
                for (key, item) in map {
                    let child = at(place, key);
                    if key.contains('\0') {
                        self.add(&child, "must not contain a NUL character");
                    }
                    self.no_nul(item, &child);
                }
            }
            _ => {}
        }
    }
}

/// The closed list of error codes a lesson may use.
pub fn check_error_codes(file: &str, text: &str) -> (Vec<Problem>, BTreeSet<String>) {
    let (value, lines) = match parse(file, text) {
        Ok(parsed) => parsed,
        Err(problem) => return (vec![problem], BTreeSet::new()),
    };
    let mut check = Check::new(file, &lines);
    let mut codes = BTreeSet::new();
    check.no_nul(&value, "");
    if let Some(items) = check.array(&value, "") {
        for (index, item) in items.iter().enumerate() {
            let place = format!("[{index}]");
            let Some(map) = check.object(item, &place, &["code", "name"]) else {
                continue;
            };
            check.both(&map["name"], &at(&place, "name"));
            let Some(code) = check.text(&map["code"], &at(&place, "code")) else {
                continue;
            };
            if !check.require(
                ErrorCode::parse(code).is_some(),
                &at(&place, "code"),
                "is not a known error code (ABC-NN)",
            ) {
                continue;
            }
            if !codes.insert(code.to_owned()) {
                check.add(&at(&place, "code"), "code is repeated");
            }
        }
    }
    (check.problems, codes)
}

/// A topic of the map, in map order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTopic {
    pub code: String,
    pub level: i16,
    pub title: Value,
    pub title_vi: String,
    pub title_en: String,
    pub error_codes: Vec<String>,
    pub prerequisites: Vec<String>,
}

#[derive(Debug, Default)]
pub struct MapOutcome {
    pub problems: Vec<Problem>,
    pub topics: Vec<MapTopic>,
    /// The map is over a limit: nothing else is read.
    pub refused: bool,
}

/// `GR-<1-4>-<NN>` with NN from 01 to 99; the level is the first digit.
pub fn topic_level(code: &str) -> Option<i16> {
    let rest = code.strip_prefix("GR-")?;
    let (level, number) = rest.split_once('-')?;
    let level: i16 = level.parse().ok().filter(|level| (1..=4).contains(level))?;
    let valid = level.to_string() == rest[..1]
        && number.len() == 2
        && number.bytes().all(|byte| byte.is_ascii_digit())
        && number != "00";
    valid.then_some(level)
}

pub fn check_topic_map(file: &str, text: &str, codes: &BTreeSet<String>) -> MapOutcome {
    let (value, lines) = match parse(file, text) {
        Ok(parsed) => parsed,
        Err(problem) => {
            return MapOutcome {
                problems: vec![problem],
                ..MapOutcome::default()
            };
        }
    };
    let mut check = Check::new(file, &lines);
    check.no_nul(&value, "");
    let mut topics: Vec<MapTopic> = Vec::new();
    let mut refused = false;
    if let Some(map) = check.object(&value, "", &["topics"])
        && let Some(items) = check.array(&map["topics"], "topics")
    {
        if items.len() > MAX_TOPICS {
            check.add("topics", format!("more than {MAX_TOPICS} topics"));
            refused = true;
        } else {
            map_entries(&mut check, items, codes, &mut topics);
        }
    }
    MapOutcome {
        problems: check.problems,
        topics,
        refused,
    }
}

fn map_entries(
    check: &mut Check<'_>,
    items: &[Value],
    codes: &BTreeSet<String>,
    topics: &mut Vec<MapTopic>,
) {
    let mut first_index: BTreeMap<String, usize> = BTreeMap::new();
    let mut per_level: BTreeMap<i16, usize> = BTreeMap::new();
    let mut previous: Option<String> = None;
    for (index, item) in items.iter().enumerate() {
        let place = format!("topics[{index}]");
        let Some(map) = check.object(
            item,
            &place,
            &["code", "title", "error_codes", "prerequisites"],
        ) else {
            continue;
        };
        let code_place = at(&place, "code");
        let level =
            check
                .text(&map["code"], &code_place)
                .and_then(|code| match topic_level(code) {
                    Some(level) => Some((code, level)),
                    None => {
                        check.add(
                            &code_place,
                            "must look like GR-1-01 (level 1 to 4, number 01 to 99)",
                        );
                        None
                    }
                });
        if let Some((code, level)) = level {
            if first_index.contains_key(code) {
                check.add(&code_place, "code is repeated");
            } else if previous.as_deref().is_some_and(|before| code < before) {
                check.add(&code_place, "topics must be sorted by code");
            }
            first_index.entry(code.to_owned()).or_insert(index);
            previous = Some(code.to_owned());
            let count = per_level.entry(level).or_insert(0);
            *count += 1;
            if *count > MAX_TOPICS_PER_LEVEL {
                check.add(
                    &place,
                    format!("more than {MAX_TOPICS_PER_LEVEL} topics in level {level}"),
                );
            }
        }
        let title = check.both(&map["title"], &at(&place, "title"));
        if let Some((vi, en)) = title {
            for (language, text) in [("vi", vi), ("en", en)] {
                check.require(
                    text.chars().count() <= MAX_TITLE_CHARS,
                    &format!("{place}.title.{language}"),
                    "is longer than 120 characters",
                );
            }
        }
        let error_codes = check.strings(&map["error_codes"], &at(&place, "error_codes"));
        if let Some(listed) = &error_codes {
            check.require(
                !listed.is_empty(),
                &at(&place, "error_codes"),
                "must not be empty",
            );
            for (position, code) in listed.iter().enumerate() {
                check.require(
                    codes.contains(*code),
                    &format!("{place}.error_codes[{position}]"),
                    "is not in error-codes.json",
                );
            }
        }
        let prerequisites = check.strings(&map["prerequisites"], &at(&place, "prerequisites"));
        if let Some(listed) = &prerequisites {
            for (position, code) in listed.iter().enumerate() {
                let known = first_index.get(*code).is_some_and(|before| *before < index);
                check.require(
                    known,
                    &format!("{place}.prerequisites[{position}]"),
                    "must be a topic that comes earlier in the map",
                );
            }
        }
        if let (Some((code, level)), Some((vi, en)), Some(error_codes), Some(prerequisites)) =
            (level, title, error_codes, prerequisites)
        {
            topics.push(MapTopic {
                code: code.to_owned(),
                level,
                title: map["title"].clone(),
                title_vi: vi.to_owned(),
                title_en: en.to_owned(),
                error_codes: error_codes.iter().map(|code| (*code).to_owned()).collect(),
                prerequisites: prerequisites
                    .iter()
                    .map(|code| (*code).to_owned())
                    .collect(),
            });
        }
    }
}

/// An exercise as it will be stored.
#[derive(Debug, Clone)]
pub struct ExerciseFile {
    pub id: String,
    pub kind: ExerciseKind,
    pub error_code: String,
    pub content: Value,
    pub hash: String,
}

/// A lesson file that passed every check, with what is stored for it.
#[derive(Debug, Clone)]
pub struct LessonFile {
    pub file: String,
    pub code: String,
    pub version: i32,
    pub origin: Origin,
    pub reviewer: Option<String>,
    pub content: Value,
    pub exercises: Vec<ExerciseFile>,
}

#[derive(Debug, Default)]
pub struct LessonOutcome {
    pub problems: Vec<Problem>,
    /// The `code` field when it has the right shape, for the checks across files.
    pub code: Option<String>,
    pub version: Option<i32>,
    pub lesson: Option<LessonFile>,
    pub lines: LineMap,
}

pub fn check_lesson(
    file: &str,
    text: &str,
    stem: &str,
    codes: &BTreeSet<String>,
    map: &[MapTopic],
) -> LessonOutcome {
    let (value, lines) = match parse(file, text) {
        Ok(parsed) => parsed,
        Err(problem) => {
            return LessonOutcome {
                problems: vec![problem],
                ..LessonOutcome::default()
            };
        }
    };
    let mut check = Check::new(file, &lines);
    check.no_nul(&value, "");
    let built = lesson(&mut check, &value, stem, codes, map);
    let (code, version, lesson) = match built {
        Some(built) => {
            let ready = check.problems.is_empty();
            (
                Some(built.0.clone()),
                Some(built.1),
                ready.then_some(built.2),
            )
        }
        None => (None, None, None),
    };
    let problems = check.problems;
    LessonOutcome {
        problems,
        code,
        version,
        lesson: lesson.map(|mut lesson| {
            file.clone_into(&mut lesson.file);
            lesson
        }),
        lines,
    }
}

fn lesson(
    check: &mut Check<'_>,
    value: &Value,
    stem: &str,
    codes: &BTreeSet<String>,
    map: &[MapTopic],
) -> Option<(String, i32, LessonFile)> {
    let fields = check.object(value, "", LESSON_FIELDS)?;
    let code = match check.text(&fields["code"], "code") {
        Some(code) if topic_level(code).is_some() => Some(code),
        Some(_) => {
            check.add(
                "code",
                "must look like GR-1-01 (level 1 to 4, number 01 to 99)",
            );
            None
        }
        None => None,
    };
    let level_of_code = code.and_then(topic_level);
    if let Some(code) = code {
        check.require(code == stem, "code", "must equal the file name");
    }
    match (fields["level"].as_i64(), level_of_code) {
        (Some(level), Some(expected)) => {
            check.require(
                level == i64::from(expected),
                "level",
                "must be the first digit of the code",
            );
        }
        (None, _) => {
            check.add("level", "must be a whole number");
        }
        _ => {}
    }
    let entry = code.and_then(|code| map.iter().find(|topic| topic.code == code));
    if let Some(code) = code
        && entry.is_none()
    {
        check.add("code", format!("{code} is not in topic-map.json"));
    }
    let title = check.both(&fields["title"], "title");
    let error_codes = check.strings(&fields["error_codes"], "error_codes");
    let prerequisites = check.strings(&fields["prerequisites"], "prerequisites");
    if let Some(entry) = entry {
        if title.is_some() {
            check.require(
                fields["title"] == entry.title,
                "title",
                "differs from topic-map.json",
            );
        }
        if let Some(listed) = &error_codes {
            check.require(
                listed
                    .iter()
                    .copied()
                    .eq(entry.error_codes.iter().map(String::as_str)),
                "error_codes",
                "differs from topic-map.json",
            );
        }
        if let Some(listed) = &prerequisites {
            check.require(
                listed
                    .iter()
                    .copied()
                    .eq(entry.prerequisites.iter().map(String::as_str)),
                "prerequisites",
                "differs from topic-map.json",
            );
        }
    }

    let version = match fields["version"].as_i64() {
        Some(version) if (1..=i64::from(i32::MAX)).contains(&version) => {
            i32::try_from(version).ok()
        }
        _ => {
            check.add("version", "must be a whole number from 1");
            None
        }
    };
    let origin = match check.string(&fields["origin"], "origin") {
        Some(text) => match Origin::parse(text) {
            Some(origin @ (Origin::AiChecked | Origin::TeacherReviewed)) => Some(origin),
            _ => {
                check.add("origin", "must be ai_checked or teacher_reviewed");
                None
            }
        },
        None => None,
    };
    let reviewer = reviewer(check, &fields["reviewer"], origin);

    let examples = check.array(&fields["examples"], "examples");
    if let Some(items) = examples {
        check.require(
            (3..=4).contains(&items.len()),
            "examples",
            "needs 3 to 4 items",
        );
        for (index, item) in items.iter().enumerate() {
            let place = format!("examples[{index}]");
            if let Some(example) = check.object(item, &place, &["sentence", "translation_vi"]) {
                check.text(&example["sentence"], &at(&place, "sentence"));
                check.text(&example["translation_vi"], &at(&place, "translation_vi"));
            }
        }
    }

    if let Some((vi, en)) = check.both(&fields["rule"], "rule") {
        for (language, text) in [("vi", vi), ("en", en)] {
            let count = text.split_whitespace().count();
            check.require(
                count <= MAX_RULE_WORDS,
                &format!("rule.{language}"),
                &format!("has {count} words, the limit is {MAX_RULE_WORDS}"),
            );
        }
    }

    if let Some(items) = check.array(&fields["common_mistakes"], "common_mistakes") {
        check.require(
            items.len() >= MIN_MISTAKES,
            "common_mistakes",
            "needs at least 2 items",
        );
        for (index, item) in items.iter().enumerate() {
            let place = format!("common_mistakes[{index}]");
            let Some(mistake) = check.object(item, &place, &["wrong", "right", "note"]) else {
                continue;
            };
            check.both(&mistake["note"], &at(&place, "note"));
            let wrong = check.text(&mistake["wrong"], &at(&place, "wrong"));
            let right = check.text(&mistake["right"], &at(&place, "right"));
            if let (Some(wrong), Some(right)) = (wrong, right) {
                check.require(
                    normalise(wrong) != normalise(right),
                    &place,
                    "wrong and right are the same",
                );
            }
        }
    }

    check.both(&fields["use_task"], "use_task");
    sources(check, &fields["sources"]);

    let exercises = match (check.array(&fields["exercises"], "exercises"), code) {
        (Some(items), Some(code)) => exercises(check, items, code, codes),
        _ => Vec::new(),
    };

    let content = json!({
        "title": fields["title"],
        "examples": fields["examples"],
        "rule": fields["rule"],
        "common_mistakes": fields["common_mistakes"],
        "use_task": fields["use_task"],
        "sources": fields["sources"],
    });
    check.require(
        stored_size(&content) <= LESSON_BYTES,
        "(file)",
        "the lesson part is larger than 64 KiB",
    );
    let (code, version, origin) = (code?, version?, origin?);
    Some((
        code.to_owned(),
        version,
        LessonFile {
            file: String::new(),
            code: code.to_owned(),
            version,
            origin,
            reviewer,
            content,
            exercises,
        },
    ))
}

fn reviewer(check: &mut Check<'_>, value: &Value, origin: Option<Origin>) -> Option<String> {
    match origin {
        Some(Origin::AiChecked) => {
            check.require(value.is_null(), "reviewer", "must be null for ai_checked");
            None
        }
        Some(_) => {
            let name = check.text(value, "reviewer")?;
            check.require(
                name.chars().count() <= 120,
                "reviewer",
                "is longer than 120 characters",
            );
            Some(name.to_owned())
        }
        None => None,
    }
}

fn sources(check: &mut Check<'_>, value: &Value) {
    let Some(items) = check.array(value, "sources") else {
        return;
    };
    check.require(!items.is_empty(), "sources", "needs at least one source");
    for (index, item) in items.iter().enumerate() {
        let place = format!("sources[{index}]");
        let Some(source) = check.object(item, &place, &["title", "url", "licence"]) else {
            continue;
        };
        check.text(&source["title"], &at(&place, "title"));
        check.text(&source["licence"], &at(&place, "licence"));
        if let Some(url) = check.text(&source["url"], &at(&place, "url")) {
            check.require(
                url.starts_with("https://"),
                &at(&place, "url"),
                "must be an https link",
            );
        }
    }
}

fn exercises(
    check: &mut Check<'_>,
    items: &[Value],
    code: &str,
    codes: &BTreeSet<String>,
) -> Vec<ExerciseFile> {
    check.require(
        items.len() >= MIN_EXERCISES,
        "exercises",
        "needs at least 12 exercises",
    );
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut kinds: BTreeSet<&'static str> = BTreeSet::new();
    let mut built: Vec<(usize, ExerciseFile)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let place = format!("exercises[{index}]");
        if let Some(kind) = item
            .get("kind")
            .and_then(Value::as_str)
            .and_then(ExerciseKind::parse)
            && KINDS.contains(&kind)
        {
            kinds.insert(kind.as_str());
        }
        let id = item.get("id").and_then(Value::as_str);
        let repeated = id.is_some_and(|id| !ids.insert(id.to_owned()));
        if repeated {
            check.add(&at(&place, "id"), "id is repeated");
        }
        if let Some(exercise) = exercise(check, item, &place, code, codes) {
            built.push((index, exercise));
        }
    }
    check.require(
        kinds.len() >= MIN_KINDS,
        "exercises",
        "needs at least 3 different kinds",
    );
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut twins: Vec<(usize, usize)> = Vec::new();
    for (index, exercise) in &built {
        match seen.get(exercise.hash.as_str()) {
            Some(first) => twins.push((*first, *index)),
            None => {
                seen.insert(&exercise.hash, *index);
            }
        }
    }
    for (first, second) in twins {
        check.add(
            &format!("exercises[{first}]"),
            format!("same exercise twice (also exercises[{second}])"),
        );
        check.add(
            &format!("exercises[{second}]"),
            format!("same exercise twice (also exercises[{first}])"),
        );
    }
    built.into_iter().map(|(_, exercise)| exercise).collect()
}

fn exercise(
    check: &mut Check<'_>,
    value: &Value,
    place: &str,
    code: &str,
    codes: &BTreeSet<String>,
) -> Option<ExerciseFile> {
    let before = check.problems.len();
    let fields = check.object(value, place, EXERCISE_FIELDS)?;
    let id = check.text(&fields["id"], &at(place, "id"));
    if let Some(id) = id {
        let number = id.strip_prefix(&format!("{code}-E"));
        let valid = number.is_some_and(|number| {
            number.len() == 2 && number.bytes().all(|byte| byte.is_ascii_digit()) && number != "00"
        });
        check.require(
            valid,
            &at(place, "id"),
            &format!("must look like {code}-E01"),
        );
    }
    let kind = match check.string(&fields["kind"], &at(place, "kind")) {
        Some("own_sentence") => {
            check.add(
                &at(place, "kind"),
                "own_sentence is not a file kind: the use step is `use_task`",
            );
            None
        }
        Some(text) => match ExerciseKind::parse(text) {
            Some(kind) => Some(kind),
            None => {
                check.add(&at(place, "kind"), format!("unknown kind {text:?}"));
                None
            }
        },
        None => None,
    };
    let instruction = check.both(&fields["instruction"], &at(place, "instruction"));
    check.both(&fields["explanation"], &at(place, "explanation"));
    let text = check.string(&fields["text"], &at(place, "text"));
    let options = check.strings(&fields["options"], &at(place, "options"));
    let pieces = check.strings(&fields["pieces"], &at(place, "pieces"));
    let accepted = check.strings(&fields["accepted"], &at(place, "accepted"));
    let distractors = check.strings(&fields["distractors"], &at(place, "distractors"));
    let error_code = check.text(&fields["error_code"], &at(place, "error_code"));
    if let Some(error_code) = error_code {
        check.require(
            codes.contains(error_code),
            &at(place, "error_code"),
            "is not in error-codes.json",
        );
    }
    if let Some(accepted) = &accepted {
        check.require(
            !accepted.is_empty(),
            &at(place, "accepted"),
            "needs at least one accepted answer",
        );
    }
    if let (Some(accepted), Some(distractors)) = (&accepted, &distractors) {
        let keys: BTreeSet<String> = accepted.iter().map(|answer| normalise(answer)).collect();
        for (position, distractor) in distractors.iter().enumerate() {
            check.require(
                !keys.contains(&normalise(distractor)),
                &format!("{}[{position}]", at(place, "distractors")),
                "accepted answer is also a distractor",
            );
        }
    }
    let (kind, text, options, pieces, accepted) = (kind?, text?, options?, pieces?, accepted?);
    let parts = Parts {
        text,
        options: &options,
        pieces: &pieces,
        accepted: &accepted,
        distractors: distractors.as_deref().unwrap_or_default(),
    };
    kind_rules(check, place, kind, &parts);
    let stored_text = match kind {
        ExerciseKind::Reorder => None,
        ExerciseKind::Combine => Some(sentences(text).join("\n")),
        _ => Some(text.to_owned()),
    };
    let content = json!({
        "instruction": fields["instruction"],
        "text": stored_text,
        "options": fields["options"],
        "pieces": fields["pieces"],
        "accepted": fields["accepted"],
        "distractors": fields["distractors"],
        "explanation": fields["explanation"],
    });
    check.require(
        stored_size(&content) <= EXERCISE_BYTES,
        place,
        "the exercise is larger than 16 KiB",
    );
    if check.problems.len() != before {
        return None;
    }
    let (_, instruction_en) = instruction?;
    let strings = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    let hash = exercise_hash(&HashInput {
        kind: kind.as_str(),
        instruction_en,
        text: stored_text.as_deref(),
        options: &strings(&options),
        pieces: &strings(&pieces),
        accepted: &strings(&accepted),
    });
    Some(ExerciseFile {
        id: id?.to_owned(),
        kind,
        error_code: error_code?.to_owned(),
        content,
        hash,
    })
}

struct Parts<'a> {
    text: &'a str,
    options: &'a [&'a str],
    pieces: &'a [&'a str],
    accepted: &'a [&'a str],
    distractors: &'a [&'a str],
}

fn kind_rules(check: &mut Check<'_>, place: &str, kind: ExerciseKind, parts: &Parts<'_>) {
    let Parts {
        text,
        options,
        pieces,
        accepted,
        distractors,
    } = *parts;
    if kind != ExerciseKind::Reorder {
        check.require(
            !text.trim().is_empty(),
            &at(place, "text"),
            "must not be empty",
        );
        check.require(
            pieces.is_empty(),
            &at(place, "pieces"),
            "must be empty unless the kind is reorder",
        );
    }
    if kind != ExerciseKind::ChooseAnswer {
        check.require(
            options.is_empty(),
            &at(place, "options"),
            "must be empty unless the kind is choose_answer",
        );
    }
    match kind {
        ExerciseKind::ChooseAnswer => {
            check.require(
                !distractors.is_empty(),
                &at(place, "distractors"),
                "needs at least one distractor",
            );
            let mut wanted: Vec<&str> =
                accepted.iter().chain(distractors.iter()).copied().collect();
            let mut given: Vec<&str> = options.to_vec();
            wanted.sort_unstable();
            given.sort_unstable();
            check.require(
                wanted == given,
                &at(place, "options"),
                "must be the accepted answers plus the distractors",
            );
        }
        ExerciseKind::FillBlank | ExerciseKind::VerbForm => {
            check.require(
                text.matches("___").count() == 1,
                &at(place, "text"),
                "must have exactly one gap (___)",
            );
        }
        ExerciseKind::FixError => {
            let wrong = normalise(text);
            check.require(
                !accepted.iter().any(|answer| normalise(answer) == wrong),
                &at(place, "text"),
                "the text is already an accepted answer",
            );
        }
        ExerciseKind::Reorder => {
            check.require(
                !pieces.is_empty(),
                &at(place, "pieces"),
                "needs at least one piece",
            );
            for (position, answer) in accepted.iter().enumerate() {
                check.require(
                    uses_exactly(answer, pieces),
                    &format!("{}[{position}]", at(place, "accepted")),
                    "does not use each piece exactly once",
                );
            }
        }
        ExerciseKind::Combine => {
            check.require(
                sentences(text).len() >= 2,
                &at(place, "text"),
                "must hold at least 2 sentences",
            );
        }
        ExerciseKind::Rewrite | ExerciseKind::OwnSentence => {}
    }
}

/// A review record: any JSON object up to 32 KiB. Whether its lesson exists is checked with the
/// lesson files.
pub fn check_record(file: &str, text: &str) -> (Vec<Problem>, Option<Value>) {
    let (value, lines) = match parse(file, text) {
        Ok(parsed) => parsed,
        Err(problem) => return (vec![problem], None),
    };
    let mut check = Check::new(file, &lines);
    check.no_nul(&value, "");
    if !value.is_object() {
        check.add("record", "must be an object");
    } else if stored_size(&value) > RECORD_BYTES {
        check.add("record", "is larger than 32 KiB");
    }
    let ready = check.problems.is_empty();
    (check.problems, ready.then_some(value))
}
