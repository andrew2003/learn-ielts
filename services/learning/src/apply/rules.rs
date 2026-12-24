//! What a grading event changes in the error log, as a plan. Pure: no database, no clock, no
//! input or output. The answers in the detail are read and copied into the plan, never logged.

use common::taxonomy::{Cause, Skill, resolve_question_type};
use serde_json::Value;
use uuid::Uuid;

use crate::diagnosis::{Confidence, Diagnosis, DiagnosisInput, Given, TrapFact, diagnose};
use crate::practice::{AttemptDetail, DetailQuestion};
use crate::store::graded_events::GradedEvent;

pub const AI_ANSWER_KEY: &str = "AI_ANSWER_KEY";
pub const AI_UNREVIEWED: &str = "AI_UNREVIEWED";
pub const INTERRUPTED_BLANK: &str = "INTERRUPTED_BLANK";
const INTERRUPT_FLAGS: [&str; 2] = ["INTERRUPTED", "INTERRUPT_LIMIT_EXCEEDED"];
/// The code and the type of a question whose type the snapshot does not give or the list does
/// not know.
pub const OTHER_CODE: &str = "OTHER";
pub const OTHER_TYPE: &str = "other";

/// An error row to write.
#[derive(Debug, Clone, PartialEq)]
pub struct NewError {
    pub question_id: Uuid,
    pub number: i32,
    pub part: i32,
    pub question_type: Option<String>,
    pub code: String,
    pub given: Value,
    pub correct: Vec<String>,
    pub type_question_count: Option<i16>,
    pub suggested_cause: Option<String>,
    pub cause: Option<String>,
    pub excluded_reason: Option<&'static str>,
}

/// An error row that exists already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    pub id: Uuid,
    pub question_id: Uuid,
    pub removed: bool,
    pub excluded_reason: Option<String>,
}

/// The newest answer and key of a row that stays.
#[derive(Debug, Clone, PartialEq)]
pub struct Rewrite {
    pub id: Uuid,
    pub given: Value,
    pub correct: Vec<String>,
}

/// A question answered right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Right {
    pub question_id: Uuid,
    pub question_type: String,
    pub code: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub new_errors: Vec<NewError>,
    /// Kept rows that get the answer and key of the newest grade.
    pub rewrites: Vec<Rewrite>,
    /// Rows whose question is now right.
    pub removals: Vec<Uuid>,
    /// Rows removed earlier whose question is wrong again.
    pub restores: Vec<Uuid>,
    /// Rows left out for an unreviewed key whose key is now reviewed.
    pub lifts: Vec<Uuid>,
    pub rights: Vec<Right>,
    /// Questions that are wrong again: their `correct_answers` row goes.
    pub unrights: Vec<Uuid>,
}

fn is_blank(given: &Value) -> bool {
    match given {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items
            .iter()
            .all(|item| item.as_str().is_none_or(|text| text.trim().is_empty())),
        _ => false,
    }
}

fn given_of(value: &Value) -> Given {
    match value {
        Value::String(text) if !text.trim().is_empty() => Given::Text(text.clone()),
        Value::Array(items) if !is_blank(value) => Given::Choices(
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect(),
        ),
        _ => Given::Blank,
    }
}

/// The type of a question as `(slug, code)`; `None` slug when the type is unknown.
fn type_of(skill: Skill, question: &DetailQuestion) -> (Option<String>, String) {
    question
        .kind
        .as_deref()
        .and_then(|label| resolve_question_type(skill, label).value)
        .map_or_else(
            || (None, OTHER_CODE.to_owned()),
            |kind| {
                (
                    Some(kind.as_str().to_owned()),
                    kind.as_str().to_ascii_uppercase(),
                )
            },
        )
}

fn count_of_type(detail: &AttemptDetail, question: &DetailQuestion) -> Option<i16> {
    let kind = question.kind.as_deref()?;
    let count = detail
        .questions
        .iter()
        .filter(|other| other.kind.as_deref() == Some(kind))
        .count();
    i16::try_from(count).ok()
}

/// What the machine knows by itself about a new wrong answer: the exclusion, or a suggested
/// cause and the cause it sets (only spelling and trap with high confidence).
fn judge(
    skill: Skill,
    question: &DetailQuestion,
    interrupted: bool,
    ai_unreviewed: bool,
) -> (Option<&'static str>, Option<Cause>, Option<Cause>) {
    let blank = is_blank(&question.given);
    if ai_unreviewed {
        return (Some(AI_UNREVIEWED), None, None);
    }
    if blank && interrupted {
        return (Some(INTERRUPTED_BLANK), None, None);
    }
    let Some(kind) = question
        .kind
        .as_deref()
        .and_then(|label| resolve_question_type(skill, label).value)
    else {
        return (None, None, None);
    };
    let input = DiagnosisInput {
        question_type: kind,
        given: given_of(&question.given),
        correct: question.accepted.clone(),
        interrupted,
        guessed: false,
        has_evidence: question.evidence.is_some(),
        trap: TrapFact::Unknown,
        keywords: Vec::new(),
        blank_answer: None,
        replays: 0,
        after_replay: None,
    };
    match diagnose(&input) {
        Diagnosis::Suggest {
            cause, confidence, ..
        } => {
            let sets =
                matches!(cause, Cause::Spelling | Cause::Trap) && confidence == Confidence::High;
            (None, Some(cause), sets.then_some(cause))
        }
        Diagnosis::Excluded(_) | Diagnosis::AskBlankReason | Diagnosis::NoSuggestion => {
            (None, None, None)
        }
    }
}

/// The plan for one grade of an attempt, against the rows that exist for the attempt.
pub fn plan(event: &GradedEvent, detail: &AttemptDetail, existing: &[Existing]) -> Plan {
    let skill = event.skill;
    let interrupted = detail
        .flags
        .iter()
        .chain(event.flags.iter())
        .any(|flag| INTERRUPT_FLAGS.contains(&flag.as_str()));
    let ai_key = detail
        .flags
        .iter()
        .chain(event.flags.iter())
        .any(|flag| flag == AI_ANSWER_KEY);
    let mut plan = Plan::default();
    for question in &detail.questions {
        let row = existing
            .iter()
            .find(|row| row.question_id == question.question_id);
        let (slug, code) = type_of(skill, question);
        if question.correct {
            match row {
                Some(row) if !row.removed => {
                    plan.removals.push(row.id);
                    plan.rights.push(right_of(question, slug, code));
                }
                Some(_) => {}
                None => plan.rights.push(right_of(question, slug, code)),
            }
            continue;
        }
        let listed = event.wrong_question_ids.contains(&question.question_id);
        match row {
            None => {
                let (excluded, suggested, set) =
                    judge(skill, question, interrupted, ai_key && !listed);
                plan.new_errors.push(NewError {
                    question_id: question.question_id,
                    number: question.number,
                    part: question.part,
                    question_type: slug,
                    code,
                    given: question.given.clone(),
                    correct: question.accepted.clone(),
                    type_question_count: count_of_type(detail, question),
                    suggested_cause: suggested.map(|cause| cause.as_str().to_owned()),
                    cause: set.map(|cause| cause.as_str().to_owned()),
                    excluded_reason: excluded,
                });
                plan.unrights.push(question.question_id);
            }
            Some(row) => {
                plan.rewrites.push(Rewrite {
                    id: row.id,
                    given: question.given.clone(),
                    correct: question.accepted.clone(),
                });
                if row.removed {
                    plan.restores.push(row.id);
                    plan.unrights.push(question.question_id);
                } else if row.excluded_reason.as_deref() == Some(AI_UNREVIEWED) && listed {
                    plan.lifts.push(row.id);
                }
            }
        }
    }
    plan
}

fn right_of(question: &DetailQuestion, slug: Option<String>, code: String) -> Right {
    Right {
        question_id: question.question_id,
        question_type: slug.unwrap_or_else(|| OTHER_TYPE.to_owned()),
        code,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::OffsetDateTime;

    use super::*;
    use crate::store::graded_events::{Kind, Mode};

    fn question(n: i32, correct: bool, given: Value, accepted: &[&str]) -> DetailQuestion {
        DetailQuestion {
            question_id: Uuid::from_u128(u128::try_from(n).unwrap_or(0) + 100),
            number: n,
            part: 1,
            kind: Some("form_completion".to_owned()),
            correct,
            given,
            accepted: accepted.iter().map(|s| (*s).to_owned()).collect(),
            evidence: None,
            group: None,
            topic: None,
        }
    }

    fn detail(flags: &[&str], questions: Vec<DetailQuestion>) -> AttemptDetail {
        AttemptDetail {
            attempt_id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(2),
            skill: "listening".to_owned(),
            mode: "exam".to_owned(),
            section_id: Uuid::from_u128(3),
            test_id: Uuid::from_u128(4),
            version_id: Uuid::from_u128(5),
            grade_version: 1,
            graded_at: OffsetDateTime::UNIX_EPOCH,
            flags: flags.iter().map(|s| (*s).to_owned()).collect(),
            questions,
            submitted_at: None,
            max: None,
            band: None,
            band_note: None,
            band_table_version: None,
            source_kind: None,
            trust: None,
        }
    }

    fn event(flags: &[&str], wrong: &[Uuid], kind: Kind) -> GradedEvent {
        GradedEvent {
            event_id: Uuid::from_u128(9),
            kind,
            attempt_id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(2),
            grade_version: 1,
            correction_id: None,
            skill: Skill::Listening,
            mode: Mode::Exam,
            section_ids: vec![],
            raw: 0,
            band: None,
            flags: flags.iter().map(|s| (*s).to_owned()).collect(),
            wrong_question_ids: wrong.to_vec(),
            occurred_at: OffsetDateTime::UNIX_EPOCH,
            received_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn f09_r01_wrong_answers_become_errors_and_right_ones_are_kept_apart() {
        let questions = vec![
            question(1, false, json!("ten"), &["nine"]),
            question(2, true, json!("a"), &["a"]),
        ];
        let wrong = [questions[0].question_id];
        let plan = plan(
            &event(&[], &wrong, Kind::Graded),
            &detail(&[], questions),
            &[],
        );
        assert_eq!(plan.new_errors.len(), 1);
        assert_eq!(plan.new_errors[0].code, "FORM_COMPLETION");
        assert_eq!(plan.new_errors[0].type_question_count, Some(2));
        assert_eq!(plan.rights.len(), 1);
        assert_eq!(plan.rights[0].question_type, "form_completion");
    }

    #[test]
    fn f09_r06_the_machine_labels_only_spelling() {
        let questions = vec![
            question(1, false, json!("libary"), &["library"]),
            question(2, false, json!("zebra"), &["library"]),
        ];
        let wrong: Vec<Uuid> = questions.iter().map(|q| q.question_id).collect();
        let plan = plan(
            &event(&[], &wrong, Kind::Graded),
            &detail(&[], questions),
            &[],
        );
        assert_eq!(plan.new_errors[0].cause.as_deref(), Some("SPELLING"));
        assert_eq!(
            plan.new_errors[0].suggested_cause.as_deref(),
            Some("SPELLING")
        );
        assert_eq!(plan.new_errors[1].cause, None);
    }

    #[test]
    fn f09_r05_interrupted_blank_and_ai_key_are_left_out() {
        let questions = vec![
            question(1, false, Value::Null, &["a"]),
            question(2, false, json!("x"), &["a"]),
            question(3, false, json!("y"), &["a"]),
        ];
        let listed = [questions[0].question_id, questions[1].question_id];
        let plan = plan(
            &event(&["AI_ANSWER_KEY"], &listed, Kind::Graded),
            &detail(&["INTERRUPTED", "AI_ANSWER_KEY"], questions),
            &[],
        );
        assert_eq!(plan.new_errors[0].excluded_reason, Some(INTERRUPTED_BLANK));
        assert_eq!(plan.new_errors[1].excluded_reason, None);
        assert_eq!(plan.new_errors[2].excluded_reason, Some(AI_UNREVIEWED));
    }

    #[test]
    fn f09_r14_regrade_flips_rows_both_ways() {
        let questions = vec![
            question(1, true, json!("a"), &["a"]),
            question(2, false, json!("b"), &["a"]),
            question(3, false, json!("b"), &["a"]),
        ];
        let existing = vec![
            Existing {
                id: Uuid::from_u128(11),
                question_id: questions[0].question_id,
                removed: false,
                excluded_reason: None,
            },
            Existing {
                id: Uuid::from_u128(12),
                question_id: questions[1].question_id,
                removed: true,
                excluded_reason: None,
            },
            Existing {
                id: Uuid::from_u128(13),
                question_id: questions[2].question_id,
                removed: false,
                excluded_reason: Some("AI_UNREVIEWED".to_owned()),
            },
        ];
        let wrong = [questions[1].question_id, questions[2].question_id];
        let plan = plan(
            &event(&[], &wrong, Kind::Regraded),
            &detail(&[], questions),
            &existing,
        );
        assert_eq!(plan.removals, vec![Uuid::from_u128(11)]);
        assert_eq!(plan.restores, vec![Uuid::from_u128(12)]);
        assert_eq!(plan.lifts, vec![Uuid::from_u128(13)]);
        assert_eq!(plan.unrights.len(), 1);
        assert_eq!(plan.rights.len(), 1);
        assert_eq!(plan.rewrites.len(), 2);
        assert!(plan.new_errors.is_empty());
    }

    #[test]
    fn f09_r14_regrade_that_makes_a_right_question_wrong_drops_its_right_row() {
        let questions = vec![question(1, false, json!("b"), &["a"])];
        let wrong = [questions[0].question_id];
        let plan = plan(
            &event(&[], &wrong, Kind::Regraded),
            &detail(&[], questions),
            &[],
        );
        assert_eq!(plan.new_errors.len(), 1);
        assert_eq!(plan.unrights, wrong.to_vec());
        assert!(plan.rights.is_empty());
    }

    #[test]
    fn unknown_type_is_other() {
        let mut q = question(1, false, json!("x"), &["a"]);
        q.kind = Some("brand_new".to_owned());
        let wrong = [q.question_id];
        let plan = plan(
            &event(&[], &wrong, Kind::Graded),
            &detail(&[], vec![q]),
            &[],
        );
        assert_eq!(plan.new_errors[0].code, "OTHER");
        assert_eq!(plan.new_errors[0].question_type, None);
    }
}
