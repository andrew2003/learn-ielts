//! The keys of an exam as `content` sends them. Only the fields named here are read; anything
//! else is dropped. The values are the answer key: they never go into a log or an event.

use serde::Deserialize;
use uuid::Uuid;

use super::snapshot::GroupOrder;

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct AnswerGroup {
    pub id: Uuid,
    pub questions: Vec<u32>,
    pub accepted_set: Vec<String>,
    pub order: GroupOrder,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct AnswerItem {
    pub question_id: Uuid,
    pub number: u32,
    pub accepted: Vec<String>,
    #[serde(default)]
    pub group: Option<AnswerGroup>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct VersionAnswers {
    pub version_id: Uuid,
    pub items: Vec<AnswerItem>,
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
}
