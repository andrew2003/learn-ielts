//! The exam-safe copy of a section. Only the fields named here are read from what `content`
//! sends; anything else, at any depth, is dropped on the way in and so can never be stored or
//! served. There is no catch-all field and no `flatten`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::rules::LISTENING_QUESTIONS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    Listening,
    Reading,
    Writing,
    Speaking,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartInfo {
    pub part: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Kept for the statistics of `learning`; never sent to the exam client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

impl PartInfo {
    pub fn for_client(&self) -> PartInfo {
        PartInfo {
            topic: None,
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    Audio,
    Silence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub kind: SegmentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_start_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_end_ms: Option<u32>,
    pub play_start_ms: u32,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audio {
    pub part: u8,
    pub media_id: Uuid,
    pub duration_ms: u32,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segments: Option<Vec<Segment>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordLimit {
    pub words: i64,
    pub numbers: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupOrder {
    Any,
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: Uuid,
    pub questions: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<GroupOrder>,
}

/// One printed choice. Only these two fields are read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub letter: String,
    pub text: String,
}

/// The layout of a question group: printed text only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionGroup {
    pub position: u32,
    pub part: u8,
    #[serde(rename = "type")]
    pub kind: String,
    pub first_question: u32,
    pub last_question: u32,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ChoiceOption>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub id: Uuid,
    pub number: u32,
    pub part: u8,
    pub question_type: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_limit: Option<WordLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Group>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_group: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ChoiceOption>>,
}

/// What an attempt keeps of a section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub skill: Skill,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<String>,
    pub parts: Vec<PartInfo>,
    pub audio: Vec<Audio>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_groups: Option<Vec<QuestionGroup>>,
    pub questions: Vec<Question>,
}

/// The reasons an exam cannot be taken from a section. The codes are the ones `content` uses.
pub const SKILL_NOT_AVAILABLE: &str = "SKILL_NOT_AVAILABLE";
pub const MISSING_QUESTIONS: &str = "MISSING_QUESTIONS";
pub const MISSING_AUDIO: &str = "MISSING_AUDIO";

impl Snapshot {
    /// Reads what `content` sent, keeping only the known fields. `None` when the shape is wrong.
    pub fn from_value(value: serde_json::Value) -> Option<Self> {
        serde_json::from_value(value).ok()
    }

    pub fn question_ids(&self) -> BTreeSet<Uuid> {
        self.questions.iter().map(|question| question.id).collect()
    }

    /// The reasons this section cannot be an exam; empty when it can. A Listening exam has the
    /// questions 1 to 40 once each, and every part that has a question has its audio.
    pub fn exam_problems(&self) -> Vec<&'static str> {
        if self.skill != Skill::Listening {
            return vec![SKILL_NOT_AVAILABLE];
        }
        let mut problems = Vec::new();
        let numbers: BTreeSet<u32> = self.questions.iter().map(|q| q.number).collect();
        let ids: BTreeSet<Uuid> = self.question_ids();
        let complete = self.questions.len() == LISTENING_QUESTIONS as usize
            && numbers.len() == self.questions.len()
            && ids.len() == self.questions.len()
            && numbers.iter().copied().eq(1..=LISTENING_QUESTIONS);
        if !complete {
            problems.push(MISSING_QUESTIONS);
        }
        let audio_parts: BTreeSet<u8> = self.audio.iter().map(|audio| audio.part).collect();
        let needed: BTreeSet<u8> = self.questions.iter().map(|q| q.part).collect();
        if !needed.is_subset(&audio_parts) {
            problems.push(MISSING_AUDIO);
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    pub fn sample(parts_with_audio: &[u8]) -> serde_json::Value {
        let questions: Vec<_> = (1..=40u32)
            .map(|n| {
                json!({
                    "id": Uuid::now_v7(),
                    "number": n,
                    "part": (n - 1) / 10 + 1,
                    "question_type": "note_completion",
                    "prompt": format!("Question {n}"),
                    "word_limit": {"words": 2, "numbers": 1},
                })
            })
            .collect();
        let audio: Vec<_> = parts_with_audio
            .iter()
            .map(|part| {
                json!({
                    "part": part,
                    "media_id": Uuid::now_v7(),
                    "duration_ms": 600000,
                    "sha256": "a".repeat(64),
                })
            })
            .collect();
        json!({
            "version_id": Uuid::now_v7(),
            "test_id": Uuid::now_v7(),
            "section_id": Uuid::now_v7(),
            "skill": "listening",
            "parts": [{"part": 1}, {"part": 2}, {"part": 3}, {"part": 4}],
            "audio": audio,
            "questions": questions,
        })
    }

    #[test]
    fn a_full_listening_section_is_an_exam() {
        let snapshot = Snapshot::from_value(sample(&[1, 2, 3, 4])).unwrap();
        assert!(snapshot.exam_problems().is_empty());
    }

    #[test]
    fn f03_r08_a_part_without_audio_is_a_problem() {
        let snapshot = Snapshot::from_value(sample(&[1, 2, 4])).unwrap();
        assert_eq!(snapshot.exam_problems(), [MISSING_AUDIO]);
    }

    #[test]
    fn missing_or_repeated_numbers_are_a_problem() {
        let mut value = sample(&[1, 2, 3, 4]);
        value["questions"].as_array_mut().unwrap().pop();
        let snapshot = Snapshot::from_value(value).unwrap();
        assert_eq!(snapshot.exam_problems(), [MISSING_QUESTIONS]);
        let mut value = sample(&[1, 2, 3, 4]);
        value["questions"][5]["number"] = json!(1);
        let snapshot = Snapshot::from_value(value).unwrap();
        assert_eq!(snapshot.exam_problems(), [MISSING_QUESTIONS]);
    }

    #[test]
    fn another_skill_is_not_an_exam() {
        let mut value = sample(&[1, 2, 3, 4]);
        value["skill"] = json!("reading");
        let snapshot = Snapshot::from_value(value).unwrap();
        assert_eq!(snapshot.exam_problems(), [SKILL_NOT_AVAILABLE]);
    }

    #[test]
    fn f02_r18_unknown_fields_are_dropped_at_every_depth() {
        let mut value = sample(&[1, 2, 3, 4]);
        value["answers"] = json!(["x"]);
        value["questions"][0]["accepted"] = json!(["library"]);
        value["questions"][0]["group"] = json!({
            "id": Uuid::now_v7(),
            "questions": [1, 2],
            "order": "any",
            "accepted_set": ["A"],
        });
        value["audio"][0]["transcript"] = json!("secret words");
        value["audio"][0]["segments"] = json!([
            {"kind": "audio", "source_start_ms": 0, "source_end_ms": 5, "play_start_ms": 0,
             "duration_ms": 5, "words": ["x"]}
        ]);
        let snapshot = Snapshot::from_value(value).unwrap();
        let text = serde_json::to_string(&snapshot).unwrap();
        for name in [
            "answers",
            "accepted",
            "accepted_set",
            "transcript",
            "\"x\"",
            "library",
            "secret",
        ] {
            assert!(!text.contains(name), "{name} in {text}");
        }
        assert!(text.contains("segments"));
    }

    #[test]
    fn a_wrong_shape_is_none() {
        assert!(Snapshot::from_value(json!({"version_id": "x"})).is_none());
        assert!(Snapshot::from_value(json!([1])).is_none());
    }
}
