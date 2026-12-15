//! `import.classify`: the topic of a completed Listening test, the setting and accent of each part
//! and the question type of each group, only from the fixed lists and only where the model is sure.
//! This file holds the rules with no network: the input, the material, what is asked, the text sent
//! to the model and what is kept of its reply. The material holds no answer and no key; a label the
//! user set is never asked and never returned.

use std::collections::BTreeSet;

use common::taxonomy::{
    Accent, ListeningContext, MAX_LABEL_CHARS, Skill, TAXONOMY_VERSION, resolve_question_type,
    resolve_topic,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::codes::{JobCode, JobError};
use super::output::{IssueEntry, NEEDS_CHECK, Warning};
use super::shape::{Field, IssueCode, Shape};
use super::trap_mark::plain;

pub const KIND: &str = "import.classify";
pub const SCHEMA: &str = "classify@1";
pub const SKILL: &str = "listening";
pub const PURPOSE: &str = "classify";

pub const MAX_MATERIAL_BYTES: usize = 1_048_576;
pub const MAX_PARTS: usize = 4;
pub const MAX_GROUPS: usize = 40;
pub const MAX_TEXT_CHARS: usize = 600;
pub const MAX_SENTENCES_PER_PART: usize = 40;
pub const MAX_SAMPLES: usize = 3;

pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn too_large() -> JobError {
    JobError::permanent(JobCode::InputTooLarge)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub version_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInput {
    version_id: Uuid,
    skill: String,
}

/// The job input: the version and the skill. Nothing else, so no text and no label can ride in it.
pub fn parse_input(value: &Value) -> Result<Input, JobError> {
    let raw: RawInput = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    if raw.skill != SKILL {
        return Err(invalid());
    }
    Ok(Input {
        version_id: raw.version_id,
    })
}

#[derive(Deserialize, Default)]
struct RawTopicLabels {
    topic: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawPartLabels {
    context: Option<String>,
    accent: Option<String>,
}

#[derive(Deserialize)]
struct RawSentence {
    text: String,
}

#[derive(Deserialize)]
struct RawPart {
    part: u32,
    #[serde(default)]
    user_labels: RawPartLabels,
    #[serde(default)]
    sentences: Vec<RawSentence>,
}

#[derive(Deserialize)]
struct RawGroup {
    group: u32,
    part: u32,
    #[serde(default)]
    instruction: Option<String>,
    #[serde(default)]
    user_label: Option<String>,
    #[serde(default)]
    samples: Vec<String>,
}

#[derive(Deserialize)]
struct RawMaterial {
    version_id: Uuid,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    user_labels: RawTopicLabels,
    #[serde(default)]
    parts: Vec<RawPart>,
    #[serde(default)]
    groups: Vec<RawGroup>,
}

fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartMaterial {
    pub part: u32,
    pub ask_context: bool,
    pub ask_accent: bool,
    pub sentences: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMaterial {
    pub group: u32,
    pub part: u32,
    pub ask_type: bool,
    pub instruction: String,
    pub samples: Vec<String>,
}

/// The completed test as `content` serves it for this job, cut to the limits. It records which
/// labels are to be asked (those the user did not set) and how many the user set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedTest {
    pub version_id: Uuid,
    pub title: Option<String>,
    pub ask_topic: bool,
    pub parts: Vec<PartMaterial>,
    pub groups: Vec<GroupMaterial>,
    pub skipped_user_set: u32,
}

impl CompletedTest {
    /// Reads the body of the `material` call and keeps only the fields it knows: a field such as
    /// an answer is not read at all. A body that is not JSON of this shape is a problem of the
    /// server, so it is tried again; one over a limit is never kept.
    pub fn parse(bytes: &[u8]) -> Result<Self, JobError> {
        if bytes.len() > MAX_MATERIAL_BYTES {
            return Err(too_large());
        }
        let raw: RawMaterial =
            serde_json::from_slice(bytes).map_err(|_| JobError::retryable(JobCode::Internal))?;
        if raw.parts.len() > MAX_PARTS || raw.groups.len() > MAX_GROUPS {
            return Err(too_large());
        }
        let mut skipped = 0u32;
        let mut part_numbers = BTreeSet::new();
        let mut parts = Vec::new();
        for part in raw.parts {
            if !part_numbers.insert(part.part) {
                return Err(invalid());
            }
            let ask_context = part.user_labels.context.is_none();
            let ask_accent = part.user_labels.accent.is_none();
            skipped += u32::from(!ask_context) + u32::from(!ask_accent);
            parts.push(PartMaterial {
                part: part.part,
                ask_context,
                ask_accent,
                sentences: part
                    .sentences
                    .iter()
                    .take(MAX_SENTENCES_PER_PART)
                    .map(|sentence| cut(&sentence.text))
                    .collect(),
            });
        }
        let mut group_numbers = BTreeSet::new();
        let mut groups = Vec::new();
        for group in raw.groups {
            if !group_numbers.insert(group.group) {
                return Err(invalid());
            }
            let ask_type = group.user_label.is_none();
            skipped += u32::from(!ask_type);
            groups.push(GroupMaterial {
                group: group.group,
                part: group.part,
                ask_type,
                instruction: cut(group.instruction.as_deref().unwrap_or_default()),
                samples: group
                    .samples
                    .iter()
                    .take(MAX_SAMPLES)
                    .map(|sample| cut(sample))
                    .collect(),
            });
        }
        let ask_topic = raw.user_labels.topic.is_none();
        skipped += u32::from(!ask_topic);
        Ok(Self {
            version_id: raw.version_id,
            title: raw.title.as_deref().map(cut),
            ask_topic,
            parts,
            groups,
            skipped_user_set: skipped,
        })
    }

    /// Whether the model has anything to say.
    pub fn nothing_to_ask(&self) -> bool {
        !self.ask_topic
            && self
                .parts
                .iter()
                .all(|part| !part.ask_context && !part.ask_accent)
            && self.groups.iter().all(|group| !group.ask_type)
    }
}

fn label_shape() -> Shape {
    Shape::nullable(Shape::Object(vec![
        Field::required(
            "label",
            Shape::Str {
                max_len: MAX_LABEL_CHARS,
            },
        ),
        Field::required("confidence", Shape::Number),
    ]))
}

/// What the model must return. Values are read loosely here; the code judges them.
pub fn reply_shape() -> Shape {
    Shape::Object(vec![
        Field::optional("topic", label_shape()),
        Field::required(
            "parts",
            Shape::array(
                Shape::Object(vec![
                    Field::required("part", Shape::Int { min: 0, max: 9999 }),
                    Field::optional("context", label_shape()),
                    Field::optional("accent", label_shape()),
                ]),
                MAX_PARTS,
            ),
        ),
        Field::required(
            "groups",
            Shape::array(
                Shape::Object(vec![
                    Field::required("group", Shape::Int { min: 0, max: 9999 }),
                    Field::optional("question_type", label_shape()),
                ]),
                MAX_GROUPS,
            ),
        ),
    ])
}

fn wanted(part: &PartMaterial) -> Vec<&'static str> {
    let mut labels = Vec::new();
    if part.ask_context {
        labels.push("context");
    }
    if part.ask_accent {
        labels.push("accent");
    }
    labels
}

/// The one text part of the request: only what is asked, each block inside marker lines. A group or
/// a part whose labels the user set is not in it, so the model never sees them.
pub fn user_text(material: &CompletedTest) -> String {
    let mut text = String::new();
    if material.ask_topic {
        text.push_str("<<<TEST>>>\nLabel: topic\n");
        if let Some(title) = &material.title {
            text.push_str(&format!("Title: {}\n", plain(title)));
        }
        text.push_str("<<<END>>>\n");
    }
    for part in &material.parts {
        let labels = wanted(part);
        if labels.is_empty() && !material.ask_topic {
            continue;
        }
        text.push_str(&format!("<<<PART {}>>>\n", part.part));
        if !labels.is_empty() {
            text.push_str(&format!("Label: {}\n", labels.join(", ")));
        }
        for sentence in &part.sentences {
            text.push_str(&plain(sentence));
            text.push('\n');
        }
        text.push_str("<<<END>>>\n");
    }
    for group in material.groups.iter().filter(|group| group.ask_type) {
        text.push_str(&format!(
            "<<<GROUP {}>>>\nLabel: question_type\nPart: {}\nInstruction: {}\n",
            group.group,
            group.part,
            plain(&group.instruction)
        ));
        for sample in &group.samples {
            text.push_str(&format!("Sample: {}\n", plain(sample)));
        }
        text.push_str("<<<END>>>\n");
    }
    text
}

#[derive(Debug, Clone, PartialEq)]
pub struct Labelled {
    pub value: &'static str,
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartLabels {
    pub part: u32,
    pub context: Option<Labelled>,
    pub accent: Option<Labelled>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupLabel {
    pub group: u32,
    pub question_type: Option<Labelled>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kept {
    pub topic: Option<Labelled>,
    pub parts: Vec<PartLabels>,
    pub groups: Vec<GroupLabel>,
    pub warnings: Vec<Warning>,
    pub issues: Vec<IssueEntry>,
}

fn issue(path: String, code: IssueCode) -> IssueEntry {
    IssueEntry {
        path,
        code: code.as_str(),
    }
}

fn slug(label: &str) -> String {
    label
        .trim()
        .chars()
        .map(|c| {
            if c == '-' || c == ' ' {
                '_'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// `{label, confidence}` of a reply field, or `None` for null, absent or a wrong shape.
fn read_label(value: Option<&Value>) -> Option<(String, f64)> {
    let object = value?.as_object()?;
    let label = object.get("label")?.as_str()?.to_owned();
    let confidence = object.get("confidence")?.as_f64()?;
    Some((label, confidence))
}

/// Keeps a label when the model is sure enough (and the confidence is a number from 0 to 1) and
/// the list knows it. Nothing else is ever kept.
fn confident<T>(
    reading: Option<(String, f64)>,
    min_confidence: f64,
    path: &str,
    issues: &mut Vec<IssueEntry>,
    resolve: impl FnOnce(&str) -> Option<T>,
    code_of: impl FnOnce(T) -> &'static str,
) -> Option<Labelled> {
    let (label, confidence) = reading?;
    if !(0.0..=1.0).contains(&confidence) {
        issues.push(issue(path.to_owned(), IssueCode::OutOfRange));
        return None;
    }
    if confidence < min_confidence {
        return None;
    }
    let Some(found) = resolve(&label) else {
        issues.push(issue(path.to_owned(), IssueCode::NotInList));
        return None;
    };
    Some(Labelled {
        value: code_of(found),
        confidence,
    })
}

/// Takes the labels out of a reply that passed `reply_shape`. A field that was asked and is not
/// kept is a `NEEDS_CHECK` warning at its path; a field that was not asked, a part or group that is
/// not in the material, or a repeated entry is dropped and noted as a path and a code.
pub fn keep_labels(material: &CompletedTest, reply: &Value, min_confidence: f64) -> Kept {
    let mut kept = Kept::default();
    let needs_check = |path: String, kept: &mut Kept| {
        kept.warnings.push(Warning {
            path,
            code: NEEDS_CHECK.to_owned(),
        });
    };

    if material.ask_topic {
        kept.topic = confident(
            read_label(reply.get("topic")),
            min_confidence,
            "topic",
            &mut kept.issues,
            |label| {
                let resolved = resolve_topic(label);
                (!resolved.needs_check).then_some(resolved.value)
            },
            |topic| topic.as_str(),
        );
        if kept.topic.is_none() {
            needs_check("topic".to_owned(), &mut kept);
        }
    }

    let entries = reply
        .get("parts")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut seen: BTreeSet<u32> = BTreeSet::new();
    let mut by_part: Map<String, Value> = Map::new();
    for (at, entry) in entries.iter().enumerate() {
        let number = entry
            .get("part")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok());
        let known = number.filter(|n| material.parts.iter().any(|part| part.part == *n));
        match known {
            Some(n) if seen.insert(n) => {
                by_part.insert(n.to_string(), entry.clone());
            }
            _ => kept
                .issues
                .push(issue(format!("parts[{at}]"), IssueCode::NotInList)),
        }
    }
    for part in &material.parts {
        let entry = by_part.get(&part.part.to_string());
        let mut labels = PartLabels {
            part: part.part,
            ..PartLabels::default()
        };
        if part.ask_context {
            let path = format!("parts[{}].context", part.part);
            labels.context = confident(
                read_label(entry.and_then(|e| e.get("context"))),
                min_confidence,
                &path,
                &mut kept.issues,
                |label| ListeningContext::parse(&slug(label)),
                |context| context.as_str(),
            );
            if labels.context.is_none() {
                needs_check(path, &mut kept);
            }
        }
        if part.ask_accent {
            let path = format!("parts[{}].accent", part.part);
            labels.accent = confident(
                read_label(entry.and_then(|e| e.get("accent"))),
                min_confidence,
                &path,
                &mut kept.issues,
                |label| Accent::parse(&slug(label)),
                |accent| accent.as_str(),
            );
            if labels.accent.is_none() {
                needs_check(path, &mut kept);
            }
        }
        if labels.context.is_some() || labels.accent.is_some() {
            kept.parts.push(labels);
        }
    }

    let entries = reply
        .get("groups")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut seen: BTreeSet<u32> = BTreeSet::new();
    let mut by_group: Map<String, Value> = Map::new();
    for (at, entry) in entries.iter().enumerate() {
        let number = entry
            .get("group")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok());
        let known = number.filter(|n| material.groups.iter().any(|group| group.group == *n));
        match known {
            Some(n) if seen.insert(n) => {
                by_group.insert(n.to_string(), entry.clone());
            }
            _ => kept
                .issues
                .push(issue(format!("groups[{at}]"), IssueCode::NotInList)),
        }
    }
    for group in material.groups.iter().filter(|group| group.ask_type) {
        let path = format!("groups[{}].question_type", group.group);
        let entry = by_group.get(&group.group.to_string());
        let found = confident(
            read_label(entry.and_then(|e| e.get("question_type"))),
            min_confidence,
            &path,
            &mut kept.issues,
            |label| {
                let resolved = resolve_question_type(Skill::Listening, label);
                if resolved.needs_check {
                    None
                } else {
                    resolved.value
                }
            },
            |kind| kind.as_str(),
        );
        match found {
            Some(label) => kept.groups.push(GroupLabel {
                group: group.group,
                question_type: Some(label),
            }),
            None => needs_check(path, &mut kept),
        }
    }
    kept
}

fn label_json(label: &Labelled) -> Value {
    json!({"value": label.value, "confidence": label.confidence})
}

/// The `classify@1` output.
pub fn output_json(material: &CompletedTest, min_confidence: f64, kept: &Kept) -> Value {
    let mut output = Map::new();
    output.insert("version_id".to_owned(), json!(material.version_id));
    output.insert("taxonomy_version".to_owned(), json!(TAXONOMY_VERSION));
    output.insert("min_confidence".to_owned(), json!(min_confidence));
    if let Some(topic) = &kept.topic {
        output.insert("topic".to_owned(), label_json(topic));
    }
    let parts: Vec<Value> = kept
        .parts
        .iter()
        .map(|part| {
            let mut entry = Map::new();
            entry.insert("part".to_owned(), json!(part.part));
            if let Some(context) = &part.context {
                entry.insert("context".to_owned(), label_json(context));
            }
            if let Some(accent) = &part.accent {
                entry.insert("accent".to_owned(), label_json(accent));
            }
            Value::Object(entry)
        })
        .collect();
    let groups: Vec<Value> = kept
        .groups
        .iter()
        .filter_map(|group| {
            group
                .question_type
                .as_ref()
                .map(|label| json!({"group": group.group, "question_type": label_json(label)}))
        })
        .collect();
    output.insert("parts".to_owned(), Value::Array(parts));
    output.insert("groups".to_owned(), Value::Array(groups));
    output.insert(
        "skipped_user_set".to_owned(),
        json!(material.skipped_user_set),
    );
    Value::Object(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(body: &Value) -> CompletedTest {
        CompletedTest::parse(body.to_string().as_bytes()).unwrap()
    }

    fn body() -> Value {
        json!({
            "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0001", "skill": "listening", "title": null,
            "user_labels": {"topic": null},
            "parts": [
                {"part": 1, "user_labels": {"context": null, "accent": null},
                 "sentences": [{"index": 0, "text": "Good morning, library."}], "answer": "SECRET"},
                {"part": 2, "user_labels": {"context": "academic_lecture", "accent": null},
                 "sentences": [{"index": 0, "text": "Welcome."}]}],
            "groups": [
                {"group": 1, "part": 1, "first_number": 1, "last_number": 5,
                 "instruction": "Complete the form.", "user_label": null, "samples": ["a", "b", "c", "d"]},
                {"group": 2, "part": 2, "instruction": "Choose.", "user_label": "multiple_choice",
                 "samples": []}]
        })
    }

    #[test]
    fn f01_r23_material_counts_user_labels_and_asks_the_rest() {
        let found = material(&body());
        assert_eq!(found.skipped_user_set, 2);
        assert!(found.ask_topic);
        assert!(found.parts[0].ask_context && found.parts[0].ask_accent);
        assert!(!found.parts[1].ask_context && found.parts[1].ask_accent);
        assert!(found.groups[0].ask_type && !found.groups[1].ask_type);
        assert_eq!(found.groups[0].samples.len(), MAX_SAMPLES);
        let text = user_text(&found);
        assert!(!text.contains("SECRET") && !text.contains("GROUP 2"));
        assert!(text.contains("<<<GROUP 1>>>") && text.contains("Label: accent\n"));
    }

    #[test]
    fn f01_r23_nothing_to_ask_when_the_user_set_everything() {
        let found = material(&json!({
            "version_id": "0192e1b4-2a6d-7c80-8f44-6b7a9c0d0001",
            "user_labels": {"topic": "education"},
            "parts": [{"part": 1, "user_labels": {"context": "social_dialogue", "accent": "british"},
                       "sentences": []}],
            "groups": [{"group": 1, "part": 1, "user_label": "form_completion"}]}));
        assert!(found.nothing_to_ask());
        assert_eq!(found.skipped_user_set, 4);
    }

    #[test]
    fn f01_r10_material_limits() {
        assert_eq!(
            CompletedTest::parse(&vec![b' '; MAX_MATERIAL_BYTES + 1]),
            Err(too_large())
        );
        assert!(CompletedTest::parse(b"{not json").unwrap_err().retryable);
        let mut many = body();
        many["parts"] = json!((1..=5).map(|n| json!({"part": n})).collect::<Vec<_>>());
        assert_eq!(
            CompletedTest::parse(many.to_string().as_bytes()),
            Err(too_large())
        );
        let mut twice = body();
        twice["groups"][1]["group"] = json!(1);
        assert_eq!(
            CompletedTest::parse(twice.to_string().as_bytes()),
            Err(invalid())
        );
    }

    #[test]
    fn f01_r10_labels_are_kept_only_when_sure_and_listed() {
        let found = material(&body());
        let reply = json!({
            "topic": {"label": "Education", "confidence": 0.9},
            "parts": [
                {"part": 1, "context": {"label": "weird", "confidence": 0.99},
                 "accent": {"label": "British", "confidence": 0.4}},
                {"part": 2, "context": {"label": "academic_lecture", "confidence": 0.99},
                 "accent": {"label": "american", "confidence": 0.8}},
                {"part": 9, "accent": {"label": "american", "confidence": 0.99}},
                {"part": 2, "accent": {"label": "american", "confidence": 0.99}}],
            "groups": [
                {"group": 1, "question_type": {"label": "Form Completion", "confidence": 0.95}},
                {"group": 2, "question_type": {"label": "matching", "confidence": 0.99}}]});
        let kept = keep_labels(&found, &reply, 0.7);
        assert_eq!(kept.topic.as_ref().map(|l| l.value), Some("education"));
        assert_eq!(kept.parts.len(), 1);
        assert_eq!(kept.parts[0].part, 2);
        assert_eq!(kept.parts[0].context, None);
        assert_eq!(
            kept.parts[0].accent.as_ref().map(|l| l.value),
            Some("american")
        );
        assert_eq!(kept.groups.len(), 1);
        assert_eq!(
            kept.groups[0].question_type.as_ref().map(|l| l.value),
            Some("form_completion")
        );
        let paths: Vec<&str> = kept.warnings.iter().map(|w| w.path.as_str()).collect();
        assert_eq!(paths, ["parts[1].context", "parts[1].accent"]);
        let issues: Vec<(&str, &str)> = kept
            .issues
            .iter()
            .map(|i| (i.path.as_str(), i.code))
            .collect();
        assert_eq!(
            issues,
            [
                ("parts[2]", "NOT_IN_LIST"),
                ("parts[3]", "NOT_IN_LIST"),
                ("parts[1].context", "NOT_IN_LIST")
            ]
        );
        let output = output_json(&found, 0.7, &kept);
        assert_eq!(output["skipped_user_set"], 2);
        assert_eq!(output["topic"]["value"], "education");
    }

    #[test]
    fn f01_r10_an_unlisted_topic_is_not_turned_into_general() {
        let found = material(&body());
        let reply =
            json!({"topic": {"label": "cooking", "confidence": 0.99}, "parts": [], "groups": []});
        let kept = keep_labels(&found, &reply, 0.7);
        assert_eq!(kept.topic, None);
        assert_eq!(kept.warnings[0].path, "topic");
        let said =
            json!({"topic": {"label": "general", "confidence": 0.9}, "parts": [], "groups": []});
        assert_eq!(
            keep_labels(&found, &said, 0.7).topic.map(|l| l.value),
            Some("general")
        );
    }

    #[test]
    fn f01_r10_reply_shape_accepts_its_example_and_nulls() {
        let shape = reply_shape();
        assert!(shape.check(&shape.example()).is_ok());
        let nulls = json!({"topic": null, "parts": [{"part": 1, "context": null}], "groups": []});
        assert!(shape.check(&nulls).is_ok());
        let long = "x".repeat(MAX_LABEL_CHARS + 1);
        assert!(
            shape
                .check(
                    &json!({"topic": {"label": long, "confidence": 1}, "parts": [], "groups": []})
                )
                .is_err()
        );
    }
}
