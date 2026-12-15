//! From the snapshot, the keys of `content` and the saved answers to a score. Pure.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::domain::answers::VersionAnswers;
use crate::domain::snapshot::Snapshot;
use crate::scoring::{self, Given, GroupKey, Key};

pub struct Computed {
    pub raw: i32,
    pub max: i32,
    /// Some question has no key, so the test cannot be scored as a whole.
    pub incomplete: bool,
    /// A scored question had a key that an AI proposed and nobody reviewed.
    pub ai_key: bool,
    pub wrong_question_ids: Vec<Uuid>,
    /// One entry a question, in number order. It holds answers and keys: never logged.
    pub items: Value,
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// `responses` is the winning value of each question that has one.
pub fn compute(
    snapshot: &Snapshot,
    answers: &VersionAnswers,
    responses: &BTreeMap<Uuid, Value>,
) -> Computed {
    let by_question: BTreeMap<Uuid, _> = answers
        .items
        .iter()
        .map(|item| (item.question_id, item))
        .collect();
    let mut keys = Vec::new();
    for question in &snapshot.questions {
        let Some(item) = by_question.get(&question.id) else {
            continue;
        };
        keys.push(Key {
            question_id: question.id,
            number: question.number,
            accepted: item.accepted.clone(),
            word_limit: question.word_limit,
            group: item.group.as_ref().map(|group| GroupKey {
                id: group.id,
                questions: group.questions.clone(),
                accepted_set: group.accepted_set.clone(),
                order: group.order,
            }),
        });
    }
    let given: BTreeMap<Uuid, Given> = responses
        .iter()
        .map(|(id, value)| (*id, Given::from_value(value)))
        .collect();
    let scored: BTreeMap<Uuid, _> = scoring::grade(&keys, &given)
        .into_iter()
        .map(|item| (item.question_id, item))
        .collect();
    let mut questions: Vec<_> = snapshot.questions.iter().collect();
    questions.sort_by_key(|question| question.number);
    let mut items = Vec::with_capacity(questions.len());
    let mut wrong = Vec::new();
    let mut raw = 0;
    let mut ai_key = false;
    for question in questions {
        let given_value = responses.get(&question.id).cloned().unwrap_or(Value::Null);
        let mut item = json!({
            "question_id": question.id,
            "number": question.number,
            "part": question.part,
            "given": given_value,
            "correct": false,
            "accepted": [],
        });
        if let (Some(result), Some(key), Some(map)) = (
            scored.get(&question.id),
            by_question.get(&question.id),
            item.as_object_mut(),
        ) {
            map.insert("correct".to_owned(), json!(result.correct));
            map.insert("accepted".to_owned(), json!(key.accepted));
            map.insert("answer_source".to_owned(), json!(key.source));
            if let Some(reason) = result.reason {
                map.insert("reason".to_owned(), json!(reason.as_str()));
            }
            if let Some(evidence) = &key.evidence {
                let mut value = json!({"text": evidence.text});
                if let (Some((start, end)), Some(fields)) = (evidence.times, value.as_object_mut())
                {
                    fields.insert("start_ms".to_owned(), json!(start));
                    fields.insert("end_ms".to_owned(), json!(end));
                }
                map.insert("evidence".to_owned(), value);
            }
            if let Some(group) = &key.group {
                map.insert(
                    "group".to_owned(),
                    json!({
                        "id": group.id,
                        "questions": group.questions,
                        "accepted_set": group.accepted_set,
                        "order": match group.order {
                            crate::domain::snapshot::GroupOrder::Any => "any",
                            crate::domain::snapshot::GroupOrder::Fixed => "fixed",
                        },
                    }),
                );
            }
            ai_key |= key.is_ai();
            if result.correct {
                raw += 1;
            } else if !key.is_ai() {
                wrong.push(question.id);
            }
        }
        items.push(item);
    }
    Computed {
        raw,
        max: count(keys.len()),
        incomplete: keys.len() < snapshot.questions.len(),
        ai_key,
        wrong_question_ids: wrong,
        items: Value::Array(items),
    }
}
