//! The contract `ErrorInstance` as JSON: one builder for every call that returns an error row.

use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// An error row as stored, with the answer and the key. They are shown only when no exam is open
/// on the section.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceView {
    pub id: Uuid,
    pub pattern_id: Option<Uuid>,
    pub skill: String,
    pub attempt_id: Uuid,
    pub question_id: Uuid,
    pub question_number: i32,
    pub part: Option<i16>,
    pub section_id: Uuid,
    pub question_type: Option<String>,
    pub mode: String,
    pub cause: Option<String>,
    pub suggested_cause: Option<String>,
    pub cause_by: String,
    pub code: Option<String>,
    pub excluded_reason: Option<String>,
    pub disputed: bool,
    pub removed_reason: Option<String>,
    pub occurred_at: OffsetDateTime,
    pub given: Option<Value>,
    pub correct: Option<Value>,
}

/// The reason the learner sees: the stored one, else `DISPUTED` while the dispute stands.
fn shown_reason(view: &InstanceView) -> Option<&str> {
    view.excluded_reason
        .as_deref()
        .or_else(|| view.disputed.then_some("DISPUTED"))
}

/// A string or a list of strings; anything else (a cleared answer) is left out.
fn answer_of(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::String(text) => Some(json!(text)),
        Value::Array(items) => Some(Value::Array(
            items
                .iter()
                .filter(|item| item.is_string())
                .cloned()
                .collect(),
        )),
        _ => None,
    }
}

pub fn instance_json(view: &InstanceView, answers_locked: bool) -> Value {
    let mut out = json!({
        "id": view.id,
        "pattern_id": view.pattern_id,
        "skill": view.skill,
        "attempt_id": view.attempt_id,
        "question_id": view.question_id,
        "question_number": view.question_number,
        "part": view.part,
        "section_id": view.section_id,
        "question_type": view.question_type,
        "mode": view.mode,
        "cause": view.cause,
        "suggested_cause": view.suggested_cause,
        "cause_by": view.cause_by,
        "code": view.code,
        "excluded_reason": shown_reason(view),
        "disputed": view.disputed,
        "removed_reason": view.removed_reason,
        "occurred_at": view.occurred_at.format(&Rfc3339).unwrap_or_default(),
        "answers_locked": answers_locked,
    });
    if !answers_locked && let Value::Object(map) = &mut out {
        if let Some(given) = answer_of(view.given.as_ref()) {
            map.insert("given".to_owned(), given);
        }
        if let Some(correct) = answer_of(view.correct.as_ref()) {
            map.insert("correct".to_owned(), correct);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> InstanceView {
        InstanceView {
            id: Uuid::from_u128(1),
            pattern_id: None,
            skill: "listening".to_owned(),
            attempt_id: Uuid::from_u128(2),
            question_id: Uuid::from_u128(3),
            question_number: 3,
            part: Some(1),
            section_id: Uuid::from_u128(4),
            question_type: Some("form_completion".to_owned()),
            mode: "exam".to_owned(),
            cause: None,
            suggested_cause: None,
            cause_by: "system".to_owned(),
            code: None,
            excluded_reason: None,
            disputed: false,
            removed_reason: None,
            occurred_at: OffsetDateTime::UNIX_EPOCH,
            given: Some(json!("ten")),
            correct: Some(json!(["nine"])),
        }
    }

    #[test]
    fn f09_r05_the_shown_reason_is_the_stored_one_else_disputed() {
        let mut row = view();
        assert_eq!(instance_json(&row, false)["excluded_reason"], Value::Null);
        row.disputed = true;
        assert_eq!(instance_json(&row, false)["excluded_reason"], "DISPUTED");
        row.excluded_reason = Some("AI_UNREVIEWED".to_owned());
        assert_eq!(
            instance_json(&row, false)["excluded_reason"],
            "AI_UNREVIEWED"
        );
    }

    #[test]
    fn f02_r18_a_locked_answer_has_no_given_and_no_correct() {
        let row = view();
        let open = instance_json(&row, false);
        assert_eq!(open["given"], "ten");
        assert_eq!(open["correct"], json!(["nine"]));
        let locked = instance_json(&row, true);
        assert_eq!(locked["answers_locked"], true);
        assert!(locked.get("given").is_none() && locked.get("correct").is_none());
    }
}
