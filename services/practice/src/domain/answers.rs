//! The keys of an exam as `content` sends them. Only the fields named here are read; anything
//! else is dropped. The values are the answer key: they never go into a log or an event.

use serde::{Deserialize, Deserializer};
use uuid::Uuid;

use super::snapshot::GroupOrder;

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct AnswerGroup {
    pub id: Uuid,
    pub questions: Vec<u32>,
    pub accepted_set: Vec<String>,
    pub order: GroupOrder,
}

/// The sentence of the recording a question is answered in, with its times on the play timeline.
/// The times are both there or both missing.
#[derive(Clone, PartialEq, Eq)]
pub struct AnswerEvidence {
    pub text: String,
    pub times: Option<(i32, i32)>,
}

#[derive(Deserialize)]
struct RawEvidence {
    text: String,
    #[serde(default)]
    start_ms: Option<i32>,
    #[serde(default)]
    end_ms: Option<i32>,
}

/// An evidence of the wrong shape is dropped, and one with times that make no sense keeps its
/// text only: neither fails the grade.
fn lenient_evidence<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<AnswerEvidence>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(raw) = value.and_then(|value| serde_json::from_value::<RawEvidence>(value).ok())
    else {
        return Ok(None);
    };
    let times = match (raw.start_ms, raw.end_ms) {
        (Some(start), Some(end)) if start >= 0 && end > start => Some((start, end)),
        _ => None,
    };
    Ok(Some(AnswerEvidence {
        text: raw.text,
        times,
    }))
}

/// The source of a key an AI proposed and nobody reviewed.
pub const SOURCE_AI: &str = "ai";

fn original_source() -> String {
    "original".to_owned()
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct AnswerItem {
    pub question_id: Uuid,
    pub number: u32,
    pub accepted: Vec<String>,
    /// Where the key came from: `original`, `ai` or `user`. A key `content` did not label counts as
    /// `original`.
    #[serde(default = "original_source")]
    pub source: String,
    #[serde(default)]
    pub group: Option<AnswerGroup>,
    #[serde(default, deserialize_with = "lenient_evidence")]
    pub evidence: Option<AnswerEvidence>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct VersionAnswers {
    pub version_id: Uuid,
    pub items: Vec<AnswerItem>,
}

impl AnswerItem {
    pub fn is_ai(&self) -> bool {
        self.source == SOURCE_AI
    }
}

impl VersionAnswers {
    /// Reads what `content` sent. `None` when the shape is wrong.
    pub fn from_value(value: serde_json::Value) -> Option<Self> {
        serde_json::from_value(value).ok()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn unknown_fields_are_dropped_and_a_wrong_shape_is_none() {
        let id = Uuid::now_v7();
        let read = VersionAnswers::from_value(json!({
            "version_id": id,
            "extra": 1,
            "items": [{
                "question_id": id, "number": 1, "accepted": ["a"], "source": "user",
                "rule": "exact_case_insensitive", "note": "x"
            }]
        }))
        .unwrap();
        assert_eq!(read.items.len(), 1);
        assert!(read.items[0].group.is_none());
        assert!(VersionAnswers::from_value(json!({"items": 3})).is_none());
    }

    #[test]
    fn f02_r10_evidence_is_read_and_a_bad_one_never_fails_the_grade() {
        let id = Uuid::now_v7();
        let item = |evidence: serde_json::Value| json!({"question_id": id, "number": 1, "accepted": ["a"], "evidence": evidence});
        let read = |evidence: serde_json::Value| {
            VersionAnswers::from_value(json!({"version_id": id, "items": [item(evidence)]}))
                .unwrap()
                .items
                .remove(0)
                .evidence
        };
        let found = read(json!({"text": "t", "start_ms": 1, "end_ms": 2})).unwrap();
        assert_eq!((found.text.as_str(), found.times), ("t", Some((1, 2))));
        assert_eq!(read(json!({"text": "t"})).unwrap().times, None);
        assert_eq!(
            read(json!({"text": "t", "start_ms": 1})).unwrap().times,
            None
        );
        assert_eq!(
            read(json!({"text": "t", "start_ms": 5, "end_ms": 5}))
                .unwrap()
                .times,
            None
        );
        assert!(read(json!({"start_ms": 1, "end_ms": 2})).is_none());
        assert!(read(json!(7)).is_none());
        assert!(read(serde_json::Value::Null).is_none());
    }
}
