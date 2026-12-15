//! A Listening lesson written by AI (`listening_lesson@1`), checked before it is stored. The check
//! is structural: whether an answer is in its evidence was settled where the lesson was made, but
//! a question without evidence is never stored. Errors name the field path and carry no text.

use std::collections::BTreeSet;

use common::problem::FieldError;
use common::taxonomy::{Accent, ListeningContext, QuestionType, Skill as ListSkill, Topic};
use serde_json::{Map, Value};

pub const MAX_SENTENCES: usize = 200;
pub const MAX_QUESTIONS: usize = 12;
pub const MAX_GROUPS: usize = 4;
pub const MAX_SENTENCE_CHARS: usize = 300;
pub const MAX_PROMPT_CHARS: usize = 300;
pub const MAX_INSTRUCTION_CHARS: usize = 300;
pub const MAX_ANSWER_CHARS: usize = 40;
pub const MAX_ACCEPTED: usize = 10;
pub const MAX_SPEAKERS: usize = 4;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_ID_CHARS: usize = 20;
pub const MAX_WORD_LIMIT: i64 = 5;
const TYPED_TYPES: [&str; 4] = [
    "form_completion",
    "note_completion",
    "sentence_completion",
    "table_completion",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonSentence {
    pub speaker: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonQuestion {
    pub number: i32,
    pub prompt: String,
    pub answer: String,
    pub accepted: Vec<String>,
    /// Positions of the evidence sentences, counted from 0.
    pub evidence: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonGroup {
    pub kind: QuestionType,
    pub instruction: String,
    pub word_limit: Option<i32>,
    pub questions: Vec<LessonQuestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    pub level: i16,
    pub context: ListeningContext,
    pub accent: Accent,
    pub topic: Option<Topic>,
    pub title: Option<String>,
    pub sentences: Vec<LessonSentence>,
    pub groups: Vec<LessonGroup>,
}

impl Lesson {
    pub fn question_count(&self) -> usize {
        self.groups.iter().map(|group| group.questions.len()).sum()
    }
}

struct Check {
    errors: Vec<FieldError>,
}

impl Check {
    fn add(&mut self, field: &str, code: &str) {
        self.errors.push(FieldError::new(field, code));
    }

    fn text(&mut self, node: Option<&Value>, field: &str, max: usize) -> Option<String> {
        match node {
            None => {
                self.add(field, "REQUIRED");
                None
            }
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    self.add(field, "INVALID");
                    None
                } else if trimmed.chars().count() > max {
                    self.add(field, "TOO_LONG");
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            }
            Some(_) => {
                self.add(field, "INVALID");
                None
            }
        }
    }

    fn list<'a>(&mut self, node: Option<&'a Value>, field: &str, max: usize) -> &'a [Value] {
        match node {
            None => {
                self.add(field, "REQUIRED");
                &[]
            }
            Some(Value::Array(items)) if items.is_empty() => {
                self.add(field, "REQUIRED");
                &[]
            }
            Some(Value::Array(items)) if items.len() > max => {
                self.add(field, "TOO_MANY");
                &[]
            }
            Some(Value::Array(items)) => items,
            Some(_) => {
                self.add(field, "INVALID");
                &[]
            }
        }
    }

    fn object<'a>(
        &mut self,
        node: &'a Value,
        field: &str,
        allowed: &[&str],
    ) -> Option<&'a Map<String, Value>> {
        let Value::Object(map) = node else {
            self.add(field, "INVALID");
            return None;
        };
        for key in map.keys().filter(|key| !allowed.contains(&key.as_str())) {
            self.add(&format!("{field}.{key}"), "UNKNOWN_FIELD");
        }
        Some(map)
    }
}

/// Reads the `lesson` member of the request. Every error path starts with `lesson`.
pub fn parse_lesson(node: &Value) -> Result<Lesson, Vec<FieldError>> {
    let mut check = Check { errors: Vec::new() };
    let lesson = read(&mut check, node);
    match lesson {
        Some(lesson) if check.errors.is_empty() => Ok(lesson),
        _ => Err(check.errors),
    }
}

fn read(check: &mut Check, node: &Value) -> Option<Lesson> {
    let map = check.object(
        node,
        "lesson",
        &[
            "origin",
            "level",
            "part",
            "context",
            "accent",
            "topic",
            "title",
            "speakers",
            "sentences",
            "groups",
            "checks",
        ],
    )?;
    if map.get("origin").and_then(Value::as_str) != Some("ai_composed") {
        check.add("lesson.origin", "INVALID");
    }
    let level = map
        .get("level")
        .and_then(Value::as_i64)
        .filter(|n| (1..=4).contains(n))
        .and_then(|n| i16::try_from(n).ok());
    if level.is_none() {
        check.add("lesson.level", "INVALID");
    }
    if map.get("part").and_then(Value::as_i64) != Some(1) {
        check.add("lesson.part", "INVALID");
    }
    let context = map
        .get("context")
        .and_then(Value::as_str)
        .and_then(ListeningContext::parse);
    if context.is_none() {
        check.add("lesson.context", "INVALID");
    }
    let accent = map
        .get("accent")
        .and_then(Value::as_str)
        .and_then(Accent::parse);
    if accent.is_none() {
        check.add("lesson.accent", "INVALID");
    }
    let topic = match map.get("topic") {
        None | Some(Value::Null) => None,
        Some(Value::String(code)) => {
            let parsed = Topic::parse(code);
            if parsed.is_none() {
                check.add("lesson.topic", "INVALID");
            }
            parsed
        }
        Some(_) => {
            check.add("lesson.topic", "INVALID");
            None
        }
    };
    let title = match map.get("title") {
        None | Some(Value::Null) => None,
        other => check.text(other, "lesson.title", MAX_TITLE_CHARS),
    };
    let speakers = read_speakers(check, map.get("speakers"));
    let sentences = read_sentences(check, map.get("sentences"), &speakers);
    let groups = read_groups(check, map.get("groups"), sentences.len());
    let total: usize = groups.iter().map(|group| group.questions.len()).sum();
    if total > MAX_QUESTIONS {
        check.add("lesson.groups", "TOO_MANY");
    }
    let mut expected = 1;
    for (g, group) in groups.iter().enumerate() {
        for (q, question) in group.questions.iter().enumerate() {
            if question.number != expected {
                check.add(
                    &format!("lesson.groups[{g}].questions[{q}].number"),
                    "OUT_OF_ORDER",
                );
            }
            expected += 1;
        }
    }
    Some(Lesson {
        level: level?,
        context: context?,
        accent: accent?,
        topic,
        title,
        sentences,
        groups,
    })
}

fn read_speakers(check: &mut Check, node: Option<&Value>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for (index, item) in check
        .list(node, "lesson.speakers", MAX_SPEAKERS)
        .iter()
        .enumerate()
    {
        let field = format!("lesson.speakers[{index}]");
        let Some(map) = check.object(item, &field, &["id", "role"]) else {
            continue;
        };
        if let Some(id) = check.text(map.get("id"), &format!("{field}.id"), MAX_ID_CHARS)
            && !ids.insert(id)
        {
            check.add(&format!("{field}.id"), "DUPLICATE");
        }
        if let Some(role) = map.get("role")
            && !role.is_null()
        {
            check.text(Some(role), &format!("{field}.role"), MAX_PROMPT_CHARS);
        }
    }
    ids
}

fn read_sentences(
    check: &mut Check,
    node: Option<&Value>,
    speakers: &BTreeSet<String>,
) -> Vec<LessonSentence> {
    let mut out = Vec::new();
    for (index, item) in check
        .list(node, "lesson.sentences", MAX_SENTENCES)
        .iter()
        .enumerate()
    {
        let field = format!("lesson.sentences[{index}]");
        let Some(map) = check.object(item, &field, &["index", "speaker", "text"]) else {
            continue;
        };
        if map.get("index").and_then(Value::as_u64) != u64::try_from(index).ok() {
            check.add(&format!("{field}.index"), "OUT_OF_ORDER");
        }
        let speaker = check.text(
            map.get("speaker"),
            &format!("{field}.speaker"),
            MAX_ID_CHARS,
        );
        if speaker.as_ref().is_some_and(|id| !speakers.contains(id)) {
            check.add(&format!("{field}.speaker"), "UNKNOWN_SPEAKER");
        }
        let text = check.text(
            map.get("text"),
            &format!("{field}.text"),
            MAX_SENTENCE_CHARS,
        );
        if let (Some(speaker), Some(text)) = (speaker, text) {
            out.push(LessonSentence { speaker, text });
        }
    }
    out
}

fn read_groups(check: &mut Check, node: Option<&Value>, sentences: usize) -> Vec<LessonGroup> {
    let mut out = Vec::new();
    for (g, item) in check
        .list(node, "lesson.groups", MAX_GROUPS)
        .iter()
        .enumerate()
    {
        let field = format!("lesson.groups[{g}]");
        let Some(map) = check.object(
            item,
            &field,
            &["type", "instruction", "word_limit", "questions"],
        ) else {
            continue;
        };
        let kind = map
            .get("type")
            .and_then(Value::as_str)
            .filter(|slug| TYPED_TYPES.contains(slug))
            .and_then(|slug| QuestionType::parse(ListSkill::Listening, slug));
        if kind.is_none() {
            check.add(&format!("{field}.type"), "INVALID");
        }
        let instruction = check.text(
            map.get("instruction"),
            &format!("{field}.instruction"),
            MAX_INSTRUCTION_CHARS,
        );
        let word_limit = match map.get("word_limit") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let limit = value
                    .as_i64()
                    .filter(|n| (1..=MAX_WORD_LIMIT).contains(n))
                    .and_then(|n| i32::try_from(n).ok());
                if limit.is_none() {
                    check.add(&format!("{field}.word_limit"), "INVALID");
                }
                limit
            }
        };
        let questions = read_questions(check, map.get("questions"), &field, sentences);
        if let (Some(kind), Some(instruction)) = (kind, instruction) {
            out.push(LessonGroup {
                kind,
                instruction,
                word_limit,
                questions,
            });
        }
    }
    out
}

fn read_questions(
    check: &mut Check,
    node: Option<&Value>,
    group_field: &str,
    sentences: usize,
) -> Vec<LessonQuestion> {
    let mut out = Vec::new();
    let field = format!("{group_field}.questions");
    for (q, item) in check.list(node, &field, MAX_QUESTIONS).iter().enumerate() {
        let at = format!("{field}[{q}]");
        let Some(map) = check.object(
            item,
            &at,
            &["number", "prompt", "answer", "accepted", "evidence"],
        ) else {
            continue;
        };
        let number = map
            .get("number")
            .and_then(Value::as_i64)
            .filter(|n| (1..=40).contains(n))
            .and_then(|n| i32::try_from(n).ok());
        if number.is_none() {
            check.add(&format!("{at}.number"), "INVALID");
        }
        let prompt = check.text(map.get("prompt"), &format!("{at}.prompt"), MAX_PROMPT_CHARS);
        let answer = check.text(map.get("answer"), &format!("{at}.answer"), MAX_ANSWER_CHARS);
        let accepted = read_accepted(check, map.get("accepted"), &format!("{at}.accepted"));
        let evidence = read_evidence(
            check,
            map.get("evidence"),
            &format!("{at}.evidence"),
            sentences,
        );
        if let (Some(number), Some(prompt), Some(answer), Some(evidence)) =
            (number, prompt, answer, evidence)
        {
            out.push(LessonQuestion {
                number,
                prompt,
                answer,
                accepted,
                evidence,
            });
        }
    }
    out
}

fn read_accepted(check: &mut Check, node: Option<&Value>, field: &str) -> Vec<String> {
    match node {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) if items.len() <= MAX_ACCEPTED => items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                check.text(Some(item), &format!("{field}[{i}]"), MAX_ANSWER_CHARS)
            })
            .collect(),
        Some(Value::Array(_)) => {
            check.add(field, "TOO_MANY");
            Vec::new()
        }
        Some(_) => {
            check.add(field, "INVALID");
            Vec::new()
        }
    }
}

fn read_evidence(
    check: &mut Check,
    node: Option<&Value>,
    field: &str,
    sentences: usize,
) -> Option<Vec<usize>> {
    let items = check.list(node, field, MAX_SENTENCES);
    let mut out = Vec::new();
    let mut ok = !items.is_empty();
    for (i, item) in items.iter().enumerate() {
        match item.as_u64().and_then(|n| usize::try_from(n).ok()) {
            Some(index) if index < sentences => out.push(index),
            _ => {
                check.add(&format!("{field}[{i}]"), "OUT_OF_RANGE");
                ok = false;
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    ok.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lesson() -> Value {
        json!({
            "origin": "ai_composed", "level": 1, "part": 1,
            "context": "social_dialogue", "accent": "british", "topic": "education",
            "title": "Enrolment",
            "speakers": [{"id": "A", "role": "clerk"}, {"id": "B", "role": "student"}],
            "sentences": [
                {"index": 0, "speaker": "A", "text": "What is your name?"},
                {"index": 1, "speaker": "B", "text": "My name is Brown."}
            ],
            "groups": [{
                "type": "form_completion", "instruction": "Complete the form.", "word_limit": 1,
                "questions": [
                    {"number": 1, "prompt": "Name: ____", "answer": "Brown", "accepted": ["brown"], "evidence": [1]},
                    {"number": 2, "prompt": "Asked: ____", "answer": "name", "evidence": [0]}
                ]
            }],
            "checks": {"asked": 2, "kept": 2, "dropped": []}
        })
    }

    fn broken(change: impl FnOnce(&mut Value)) -> Vec<FieldError> {
        let mut value = lesson();
        change(&mut value);
        parse_lesson(&value).unwrap_err()
    }

    fn has(errors: &[FieldError], field: &str, code: &str) -> bool {
        errors.iter().any(|e| e.field == field && e.code == code)
    }

    #[test]
    fn f03_r04_a_good_lesson_is_read() {
        let parsed = parse_lesson(&lesson()).unwrap();
        assert_eq!(parsed.level, 1);
        assert_eq!(parsed.question_count(), 2);
        assert_eq!(parsed.groups[0].questions[0].evidence, [1]);
        assert_eq!(parsed.topic, Some(Topic::Education));
    }

    #[test]
    fn f03_r04_bad_lessons_name_the_field() {
        let e = broken(|v| v["groups"][0]["questions"][0]["evidence"] = json!([5]));
        assert!(
            has(
                &e,
                "lesson.groups[0].questions[0].evidence[0]",
                "OUT_OF_RANGE"
            ),
            "{e:?}"
        );
        let e = broken(|v| v["groups"][0]["questions"][1]["number"] = json!(4));
        assert!(
            has(&e, "lesson.groups[0].questions[1].number", "OUT_OF_ORDER"),
            "{e:?}"
        );
        let e = broken(|v| v["groups"][0]["questions"][0]["answer"] = json!("x".repeat(41)));
        assert!(
            has(&e, "lesson.groups[0].questions[0].answer", "TOO_LONG"),
            "{e:?}"
        );
        let e = broken(|v| v["groups"][0]["type"] = json!("true_false_not_given"));
        assert!(has(&e, "lesson.groups[0].type", "INVALID"), "{e:?}");
        let e = broken(|v| v["level"] = json!(5));
        assert!(has(&e, "lesson.level", "INVALID"), "{e:?}");
        let e = broken(|v| v["topic"] = json!("sports"));
        assert!(has(&e, "lesson.topic", "INVALID"), "{e:?}");
        let e = broken(|v| v["extra"] = json!(1));
        assert!(has(&e, "lesson.extra", "UNKNOWN_FIELD"), "{e:?}");
        let e = broken(|v| v["sentences"][1]["speaker"] = json!("Z"));
        assert!(
            has(&e, "lesson.sentences[1].speaker", "UNKNOWN_SPEAKER"),
            "{e:?}"
        );
        let e = broken(|v| v["groups"][0]["questions"][0]["evidence"] = json!([]));
        assert!(
            has(&e, "lesson.groups[0].questions[0].evidence", "REQUIRED"),
            "{e:?}"
        );
        let e = broken(|v| v["origin"] = json!("book"));
        assert!(has(&e, "lesson.origin", "INVALID"), "{e:?}");
    }

    #[test]
    fn f03_r04_at_most_twelve_questions_and_four_groups() {
        let e = broken(|v| {
            let questions: Vec<Value> = (1..=13)
                .map(|n| json!({"number": n, "prompt": "p ____", "answer": "a", "evidence": [0]}))
                .collect();
            v["groups"][0]["questions"] = Value::Array(questions);
        });
        assert!(has(&e, "lesson.groups[0].questions", "TOO_MANY"), "{e:?}");
    }
}
