//! The exam-safe copy of a section that `practice` keeps for an attempt. The shape is written
//! out field by field: nothing is copied by name or by `flatten`, so an answer, an accepted set,
//! evidence, a transcript, a word or a flag can never get in by accident.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::playback::{PlaybackPlan, Segment, plan};
use super::tree::SectionContent;

#[derive(Debug, Serialize)]
pub struct PartOut {
    pub part: i32,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AudioOut {
    pub part: i32,
    pub media_id: Uuid,
    /// On the play timeline: what the learner hears.
    pub duration_ms: i64,
    pub sha256: String,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Serialize)]
pub struct WordLimitOut {
    pub words: i32,
    pub numbers: i32,
}

/// The exam-safe part of an answer group: which questions it covers and whether the order
/// matters. Never its accepted set.
#[derive(Debug, Serialize)]
pub struct GroupOut {
    pub id: Uuid,
    pub questions: Vec<i32>,
    pub order: &'static str,
}

/// One printed choice: its letter and its text, nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChoiceOptionOut {
    pub letter: String,
    pub text: String,
}

/// The layout of a question group: printed text only.
#[derive(Debug, Serialize)]
pub struct QuestionGroupOut {
    pub position: i32,
    pub part: i32,
    #[serde(rename = "type")]
    pub kind: String,
    pub first_question: i32,
    pub last_question: i32,
    pub instruction: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ChoiceOptionOut>>,
}

const MAX_OPTIONS: usize = 30;
const MAX_LETTER_CHARS: usize = 8;
const MAX_OPTION_TEXT_CHARS: usize = 1000;
const MAX_INSTRUCTION_CHARS: usize = 4000;
const MAX_SHARED_TEXT_CHARS: usize = 20000;

/// The valid choices of a stored list: an object with a string `letter` (1 to 8 characters) and
/// a string `text` (up to 1000 characters). Any other entry is dropped, at most 30 are kept, and
/// `None` is returned when nothing valid is left. Other keys of an entry are never read.
pub fn clean_options(value: Option<&Value>) -> Option<Vec<ChoiceOptionOut>> {
    let list = value?.as_array()?;
    let clean: Vec<ChoiceOptionOut> = list
        .iter()
        .filter_map(|entry| {
            let letter = entry.get("letter")?.as_str()?;
            let text = entry.get("text")?.as_str()?;
            let letter_chars = letter.chars().count();
            if letter_chars == 0
                || letter_chars > MAX_LETTER_CHARS
                || text.chars().count() > MAX_OPTION_TEXT_CHARS
            {
                return None;
            }
            Some(ChoiceOptionOut {
                letter: letter.to_owned(),
                text: text.to_owned(),
            })
        })
        .take(MAX_OPTIONS)
        .collect();
    (!clean.is_empty()).then_some(clean)
}

fn cut(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

#[derive(Debug, Serialize)]
pub struct QuestionOut {
    pub id: Uuid,
    pub number: i32,
    pub part: i32,
    pub question_type: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_limit: Option<WordLimitOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_group: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ChoiceOptionOut>>,
}

#[derive(Debug, Serialize)]
pub struct SnapshotOut {
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub skill: &'static str,
    pub source_kind: String,
    pub trust: String,
    pub parts: Vec<PartOut>,
    pub audio: Vec<AudioOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub question_groups: Vec<QuestionGroupOut>,
    pub questions: Vec<QuestionOut>,
}

/// What the builder needs besides the tree.
pub struct Ids<'a> {
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub skill: &'static str,
    /// The stored id of each question of the version, by number.
    pub question_ids: &'a BTreeMap<i32, Uuid>,
    /// The stored id of each answer group, in the order of `content.answer_groups`.
    pub answer_group_ids: &'a [Uuid],
    /// The SHA-256 of each audio file.
    pub file_hashes: &'a BTreeMap<Uuid, String>,
    pub source_kind: &'a str,
    pub trust: &'a str,
    /// The topic label shown for a part, if it has one.
    pub topic_of: &'a dyn Fn(i32) -> Option<String>,
}

/// The snapshot, or `None` when a question or a file has no stored id or hash (the data does not
/// hold together, so nothing is served).
pub fn build(content: &SectionContent, ids: &Ids<'_>) -> Option<SnapshotOut> {
    let mut questions = Vec::new();
    let mut question_groups = Vec::new();
    for group in &content.groups {
        question_groups.push(QuestionGroupOut {
            position: group.position,
            part: group.part,
            kind: group.kind.clone(),
            first_question: group.first_question,
            last_question: group.last_question,
            instruction: cut(&group.instruction, MAX_INSTRUCTION_CHARS),
            shared_text: group
                .shared_text
                .as_deref()
                .map(|text| cut(text, MAX_SHARED_TEXT_CHARS)),
            options: clean_options(group.options.as_ref()),
        });
        for question in &group.questions {
            let answer_group = content
                .answer_groups
                .iter()
                .zip(ids.answer_group_ids)
                .find(|(candidate, _)| candidate.questions.contains(&question.number));
            questions.push(QuestionOut {
                id: *ids.question_ids.get(&question.number)?,
                number: question.number,
                part: question.part,
                question_type: question.question_type.clone(),
                prompt: question.prompt.clone(),
                word_limit: question.word_limit.map(|limit| WordLimitOut {
                    words: limit.words,
                    numbers: limit.numbers,
                }),
                group: answer_group.map(|(candidate, id)| GroupOut {
                    id: *id,
                    questions: candidate.questions.clone(),
                    order: candidate.order.as_str(),
                }),
                question_group: Some(group.position),
                options: clean_options(question.body.get("options")),
            });
        }
    }
    questions.sort_by_key(|question| question.number);
    let parts: BTreeSet<i32> = questions.iter().map(|question| question.part).collect();
    let mut audio = Vec::new();
    for part in &parts {
        let first = content
            .audio
            .iter()
            .filter(|file| file.part == *part)
            .min_by_key(|file| file.position);
        let Some(file) = first else { continue };
        let PlaybackPlan {
            play_duration_ms,
            segments,
            ..
        } = plan(&content.audio, &content.audio_edits, *part);
        audio.push(AudioOut {
            part: *part,
            media_id: file.file_id,
            duration_ms: play_duration_ms,
            sha256: ids.file_hashes.get(&file.file_id)?.clone(),
            segments,
        });
    }
    Some(SnapshotOut {
        version_id: ids.version_id,
        test_id: ids.test_id,
        section_id: ids.section_id,
        skill: ids.skill,
        source_kind: ids.source_kind.to_owned(),
        trust: ids.trust.to_owned(),
        parts: parts
            .into_iter()
            .map(|part| PartOut {
                part,
                title: format!("Part {part}"),
                topic: (ids.topic_of)(part),
            })
            .collect(),
        audio,
        question_groups,
        questions,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn f02_r12_bad_options_are_dropped() {
        let long_text = "x".repeat(2000);
        let many: Vec<Value> = (0..40)
            .map(|n| json!({"letter": format!("L{n}"), "text": "t"}))
            .collect();
        let mixed = json!([
            {"letter": 1, "text": "number letter"},
            {"letter": "B"},
            {"letter": "C", "text": long_text},
            {"letter": "", "text": "empty"},
            {"letter": "TOOLONGLETTER", "text": "long"},
            null,
            "plain string",
            {"letter": "D", "text": "kept", "answer": "SECRET"},
        ]);
        assert_eq!(
            clean_options(Some(&mixed)),
            Some(vec![ChoiceOptionOut {
                letter: "D".to_owned(),
                text: "kept".to_owned()
            }])
        );
        assert_eq!(
            clean_options(Some(&json!(many))).unwrap().len(),
            MAX_OPTIONS
        );
        assert_eq!(clean_options(Some(&json!([null, "a", 3]))), None);
        assert_eq!(clean_options(Some(&json!([]))), None);
        assert_eq!(clean_options(Some(&json!("A"))), None);
        assert_eq!(clean_options(Some(&json!({"letter": "A"}))), None);
        assert_eq!(clean_options(Some(&Value::Null)), None);
        assert_eq!(clean_options(None), None);
    }
}
