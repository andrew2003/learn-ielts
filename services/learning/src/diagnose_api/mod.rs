//! What the diagnosis calls decide, apart from HTTP and SQL: the order of the queue, pairs,
//! the input of the suggestion rules, and the JSON of a suggestion and of a saved diagnosis.
//! Pure. The learner's answers pass through here and are never logged.

use std::collections::HashSet;

use common::taxonomy::{Skill, resolve_question_type};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::diagnosis::{
    BlankAnswer, Confidence, Diagnosis, DiagnosisInput, ExcludedReason, Given, KeywordCheck,
    TrapFact,
};
use crate::practice::AttemptDetail;
use crate::store::diagnoses::{Instance, Stored};

pub const INTERRUPT_FLAGS: [&str; 2] = ["INTERRUPTED", "INTERRUPT_LIMIT_EXCEEDED"];
pub const MAX_EVIDENCE_CHARS: usize = 1_000;

/// What the learner did while diagnosing one question.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub user_answer: Option<Value>,
    pub replays: u32,
    pub keyword_checks: Vec<KeywordCheck>,
    pub blank_answer: Option<BlankAnswer>,
    pub guessed: bool,
}

/// Lower case, trimmed, single spaces.
pub fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn normalised_set(values: &[String]) -> Vec<String> {
    let mut set: Vec<String> = values.iter().map(|value| normalise(value)).collect();
    set.sort();
    set.dedup();
    set
}

/// The second answer after listening again: right, wrong, or not given. For a pair the two
/// answers are compared as a set with the answers of both questions.
pub fn after_replay(
    user_answer: Option<&Value>,
    accepted: &[String],
    partner_accepted: Option<&[String]>,
) -> Option<bool> {
    match user_answer? {
        Value::Null => None,
        Value::String(text) => {
            let given = normalise(text);
            Some(accepted.iter().any(|answer| normalise(answer) == given))
        }
        Value::Array(items) => {
            let given: Vec<String> = items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect();
            let mut keys: Vec<String> = accepted.to_vec();
            if let Some(partner) = partner_accepted {
                keys.extend(partner.iter().cloned());
            }
            Some(normalised_set(&given) == normalised_set(&keys))
        }
        _ => None,
    }
}

/// The stored answer of a row as the rules read it.
pub fn given_of(value: Option<&Value>) -> Given {
    match value {
        Some(Value::String(text)) if !text.trim().is_empty() => Given::Text(text.clone()),
        Some(Value::Array(items))
            if items
                .iter()
                .any(|item| item.as_str().is_some_and(|text| !text.trim().is_empty())) =>
        {
            Given::Choices(
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect(),
            )
        }
        _ => Given::Blank,
    }
}

/// The accepted answers stored with a row.
pub fn accepted_of(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Some(Value::String(text)) => vec![text.clone()],
        _ => Vec::new(),
    }
}

/// The input of the rules for one wrong answer, or `None` when the type is not known (no rule
/// applies then). `partner` holds the accepted answers of the other question of a pair.
pub fn build_input(
    instance: &Instance,
    detail: &AttemptDetail,
    facts: Option<&Facts>,
    partner: Option<&[String]>,
) -> Option<DiagnosisInput> {
    let kind = instance
        .question_type
        .as_deref()
        .and_then(|label| resolve_question_type(Skill::Listening, label).value)?;
    let accepted = accepted_of(instance.correct.as_ref());
    let has_evidence = detail
        .questions
        .iter()
        .find(|question| question.question_id == instance.question_id)
        .is_some_and(|question| question.evidence.is_some());
    let interrupted = detail
        .flags
        .iter()
        .any(|flag| INTERRUPT_FLAGS.contains(&flag.as_str()));
    let after =
        facts.and_then(|facts| after_replay(facts.user_answer.as_ref(), &accepted, partner));
    Some(DiagnosisInput {
        question_type: kind,
        given: given_of(instance.given.as_ref()),
        correct: accepted,
        interrupted,
        guessed: facts.is_some_and(|facts| facts.guessed),
        has_evidence,
        trap: TrapFact::Unknown,
        keywords: facts
            .map(|facts| facts.keyword_checks.clone())
            .unwrap_or_default(),
        blank_answer: facts.and_then(|facts| facts.blank_answer),
        replays: facts.map_or(0, |facts| facts.replays),
        after_replay: after,
    })
}

const fn confidence_text(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::High => "high",
        Confidence::Medium => "medium",
    }
}

/// The contract `CauseSuggestion`.
pub fn suggestion_json(diagnosis: Option<&Diagnosis>) -> Value {
    match diagnosis {
        Some(Diagnosis::Suggest {
            cause,
            confidence,
            why,
        }) => json!({
            "suggestion": {
                "cause": cause.as_str(),
                "confidence": confidence_text(*confidence),
                "why": why.as_str(),
            },
            "ask_blank_reason": false,
            "excluded": Value::Null,
        }),
        Some(Diagnosis::AskBlankReason) => {
            json!({"suggestion": Value::Null, "ask_blank_reason": true, "excluded": Value::Null})
        }
        Some(Diagnosis::Excluded(reason)) => json!({
            "suggestion": Value::Null,
            "ask_blank_reason": false,
            "excluded": match reason {
                ExcludedReason::Guessed => "GUESSED",
                ExcludedReason::InterruptedBlank => "INTERRUPTED_BLANK",
            },
        }),
        Some(Diagnosis::NoSuggestion) | None => {
            json!({"suggestion": Value::Null, "ask_blank_reason": false, "excluded": Value::Null})
        }
    }
}

/// One line of the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueItem {
    pub question_id: Uuid,
    pub number: i32,
    pub part: Option<i16>,
    pub question_type: Option<String>,
    pub done: bool,
    pub reasons: Vec<&'static str>,
    pub pair_question_id: Option<Uuid>,
}

/// A row the learner can diagnose: still an error, and not left out.
pub fn is_candidate(instance: &Instance) -> bool {
    !instance.removed && instance.excluded_reason.is_none()
}

/// The other wrong question of an either-order group, when there is one.
pub fn partner_of<'a>(
    instance: &Instance,
    instances: &'a [Instance],
    detail: &AttemptDetail,
) -> Option<&'a Instance> {
    let group = detail
        .questions
        .iter()
        .find(|question| question.question_id == instance.question_id)?
        .group
        .as_ref()?;
    instances.iter().find(|other| {
        other.question_id != instance.question_id
            && is_candidate(other)
            && group.questions.contains(&other.question_number)
    })
}

/// The wrong questions in the order the learner should look at them: relapsed patterns first,
/// then more errors of the same type in the last 14 days, then the lower number. A pair is one
/// item, the lower number, with the other as `pair_question_id`.
pub fn build_queue(
    instances: &[Instance],
    detail: &AttemptDetail,
    done: &HashSet<Uuid>,
) -> Vec<QueueItem> {
    let mut items: Vec<(bool, i64, QueueItem)> = Vec::new();
    for instance in instances.iter().filter(|instance| is_candidate(instance)) {
        let partner = partner_of(instance, instances, detail);
        if partner.is_some_and(|other| other.question_number < instance.question_number) {
            continue;
        }
        let relapsed = instance.pattern_status.as_deref() == Some("relapsed");
        let mut reasons = Vec::new();
        if relapsed {
            reasons.push("RELAPSED");
        }
        if instance.others_recent >= 2 {
            reasons.push("REPEATED_PATTERN");
        }
        if reasons.is_empty() {
            reasons.push("FIRST_TIME");
        }
        items.push((
            relapsed,
            instance.others_recent,
            QueueItem {
                question_id: instance.question_id,
                number: instance.question_number,
                part: instance.part,
                question_type: instance.question_type.clone(),
                done: done.contains(&instance.question_id),
                reasons,
                pair_question_id: partner.map(|other| other.question_id),
            },
        ));
    }
    items.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.cmp(&a.1))
            .then(a.2.number.cmp(&b.2.number))
    });
    items.into_iter().map(|(_, _, item)| item).collect()
}

/// The contract `Diagnosis`; the stored body never returns `op_id`.
pub fn diagnosis_json(stored: &Stored) -> Value {
    json!({
        "id": stored.id,
        "attempt_id": stored.attempt_id,
        "question_ids": stored.question_ids,
        "user_answer": stored.user_answer,
        "replays": stored.replays,
        "speed": stored.speed,
        "keyword_checks": stored.keyword_checks,
        "blank_reason": stored.blank_reason,
        "guessed": stored.guessed,
        "transcript_shown_after": stored.transcript_shown_after,
        "system_cause": stored.system_cause,
        "final_cause": stored.final_cause,
        "fix": stored.fix,
        "duration_ms": stored.duration_ms,
        "created_at": stored.created_at.format(&Rfc3339).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;
    use crate::practice::{DetailGroup, DetailQuestion};

    fn instance(number: i32, status: Option<&str>, others: i64) -> Instance {
        Instance {
            id: Uuid::from_u128(1000 + u128::try_from(number).unwrap_or(0)),
            pattern_id: None,
            question_id: Uuid::from_u128(u128::try_from(number).unwrap_or(0)),
            question_number: number,
            part: Some(1),
            question_type: Some("form_completion".to_owned()),
            given: Some(json!("x")),
            correct: Some(json!(["y"])),
            cause: None,
            occurred_at: OffsetDateTime::UNIX_EPOCH,
            removed: false,
            excluded_reason: None,
            others_recent: others,
            pattern_status: status.map(str::to_owned),
        }
    }

    fn detail(pairs: &[(i32, i32)]) -> AttemptDetail {
        let questions = (1..=10)
            .map(|number| DetailQuestion {
                question_id: Uuid::from_u128(u128::try_from(number).unwrap_or(0)),
                number,
                part: 1,
                kind: Some("form_completion".to_owned()),
                correct: false,
                given: json!("x"),
                accepted: vec!["y".to_owned()],
                evidence: None,
                group: pairs
                    .iter()
                    .find(|(a, b)| *a == number || *b == number)
                    .map(|(a, b)| DetailGroup {
                        id: Uuid::from_u128(77),
                        questions: vec![*a, *b],
                    }),
                topic: None,
            })
            .collect();
        AttemptDetail {
            attempt_id: Uuid::nil(),
            user_id: Uuid::nil(),
            skill: "listening".to_owned(),
            mode: "exam".to_owned(),
            section_id: Uuid::nil(),
            test_id: Uuid::nil(),
            version_id: Uuid::nil(),
            grade_version: 1,
            graded_at: OffsetDateTime::UNIX_EPOCH,
            flags: Vec::new(),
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

    #[test]
    fn f03_r06_queue_order_pairs_and_reasons() {
        let rows = vec![
            instance(1, None, 0),
            instance(2, None, 3),
            instance(3, Some("relapsed"), 0),
            instance(4, None, 3),
            instance(5, None, 1),
        ];
        let queue = build_queue(&rows, &detail(&[(4, 5)]), &HashSet::new());
        let numbers: Vec<i32> = queue.iter().map(|item| item.number).collect();
        assert_eq!(numbers, [3, 2, 4, 1]);
        assert_eq!(queue[0].reasons, ["RELAPSED"]);
        assert_eq!(queue[1].reasons, ["REPEATED_PATTERN"]);
        assert_eq!(queue[2].pair_question_id, Some(Uuid::from_u128(5)));
        assert_eq!(queue[3].reasons, ["FIRST_TIME"]);
    }

    #[test]
    fn f03_r06_a_removed_or_excluded_row_is_not_in_the_queue() {
        let mut rows = vec![
            instance(1, None, 0),
            instance(2, None, 0),
            instance(3, None, 0),
        ];
        rows[0].removed = true;
        rows[1].excluded_reason = Some("GUESSED".to_owned());
        let queue = build_queue(&rows, &detail(&[]), &HashSet::from([Uuid::from_u128(3)]));
        assert_eq!(queue.len(), 1);
        assert!(queue[0].done);
    }

    #[test]
    fn f03_r22_after_replay_is_right_wrong_or_not_asked() {
        let accepted = vec!["Nine".to_owned()];
        let cases = [
            (Some(json!("  NINE ")), Some(true)),
            (Some(json!("ten")), Some(false)),
            (Some(Value::Null), None),
            (None, None),
        ];
        for (answer, want) in cases {
            assert_eq!(after_replay(answer.as_ref(), &accepted, None), want);
        }
        let pair = vec!["A".to_owned()];
        let other = vec!["C".to_owned()];
        assert_eq!(
            after_replay(Some(&json!(["c", "a"])), &pair, Some(&other)),
            Some(true)
        );
        assert_eq!(
            after_replay(Some(&json!(["a", "b"])), &pair, Some(&other)),
            Some(false)
        );
    }
}
