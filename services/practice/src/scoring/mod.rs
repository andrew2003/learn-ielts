//! Grading of objective answers. Pure: no database, no clock, no network, no model. The
//! same keys and answers always give the same result.

use std::collections::BTreeMap;

use serde_json::Value;
use uuid::Uuid;

use crate::domain::snapshot::{GroupOrder, WordLimit};

pub mod group;
pub mod limit;
pub mod normalize;
pub mod numbers;
pub mod reason;
pub mod spelling_pairs;

pub use normalize::normalize;
pub use reason::Reason;

/// The "in either order" group a question belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupKey {
    pub id: Uuid,
    pub questions: Vec<u32>,
    pub accepted_set: Vec<String>,
    pub order: GroupOrder,
}

/// What is right for one question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub question_id: Uuid,
    pub number: u32,
    pub accepted: Vec<String>,
    pub word_limit: Option<WordLimit>,
    pub group: Option<GroupKey>,
}

/// What the learner wrote for one question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    Empty,
    One(String),
    Many(Vec<String>),
}

impl Given {
    /// A saved answer: a string, a list of strings, or `null` (cleared). Anything else is empty.
    pub fn from_value(value: &Value) -> Self {
        match value {
            Value::String(text) => Self::One(text.clone()),
            Value::Array(items) => Self::Many(
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect(),
            ),
            _ => Self::Empty,
        }
    }

    /// The non-blank texts, in order.
    fn texts(&self) -> Vec<&str> {
        match self {
            Given::Empty => Vec::new(),
            Given::One(text) => vec![text.as_str()],
            Given::Many(items) => items.iter().map(String::as_str).collect(),
        }
        .into_iter()
        .filter(|text| !text.trim().is_empty())
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scored {
    pub question_id: Uuid,
    pub number: u32,
    pub correct: bool,
    /// Only when `correct` is false.
    pub reason: Option<Reason>,
}

/// The comparable form of each non-blank text.
fn comparable(texts: &[String]) -> Vec<String> {
    texts
        .iter()
        .filter(|text| !text.trim().is_empty())
        .map(|text| normalize(text))
        .collect()
}

/// Grades every key. The result is sorted by question number; the order of `keys` and the
/// order of the map do not matter.
pub fn grade(keys: &[Key], given: &BTreeMap<Uuid, Given>) -> Vec<Scored> {
    let mut sorted: Vec<&Key> = keys.iter().collect();
    sorted.sort_by_key(|key| (key.number, key.question_id));
    let empty = Given::Empty;
    let value_of = |key: &Key| given.get(&key.question_id).unwrap_or(&empty);

    let mut credited: BTreeMap<Uuid, bool> = BTreeMap::new();
    let mut pool: BTreeMap<Uuid, Vec<&Key>> = BTreeMap::new();
    for key in &sorted {
        if let Some(group) = key.group.as_ref().filter(|g| g.order == GroupOrder::Any) {
            pool.entry(group.id).or_default().push(key);
        }
    }
    for members in pool.values() {
        let items: Vec<(usize, String)> = members
            .iter()
            .enumerate()
            .flat_map(|(index, key)| {
                value_of(key)
                    .texts()
                    .into_iter()
                    .map(move |text| (index, normalize(text)))
            })
            .collect();
        let mut set = members
            .first()
            .and_then(|key| key.group.as_ref())
            .map(|group| comparable(&group.accepted_set))
            .unwrap_or_default();
        if set.is_empty() {
            set = comparable(
                &members
                    .iter()
                    .flat_map(|key| key.accepted.iter().cloned())
                    .collect::<Vec<_>>(),
            );
        }
        let right = group::credit(&items, &set, members.len());
        for (key, right) in members.iter().zip(right) {
            credited.insert(key.question_id, right);
        }
    }

    sorted
        .iter()
        .map(|key| {
            let own = comparable(&key.accepted);
            let value = value_of(key);
            let texts = value.texts();
            let in_pool = key
                .group
                .as_ref()
                .filter(|group| group.order == GroupOrder::Any);
            let (correct, candidates) = match in_pool {
                Some(group) => {
                    let right = credited.get(&key.question_id).copied().unwrap_or(false);
                    let mut candidates = comparable(&group.accepted_set);
                    candidates.extend(own);
                    (right, candidates)
                }
                None => {
                    let right = match texts.as_slice() {
                        [only] => own.contains(&normalize(only)),
                        _ => false,
                    };
                    (right, own)
                }
            };
            let reason = if correct {
                None
            } else {
                Some(match texts.as_slice() {
                    [] => Reason::Empty,
                    [only] => reason::classify(only, &normalize(only), key.word_limit, &candidates),
                    _ => Reason::Wrong,
                })
            };
            Scored {
                question_id: key.question_id,
                number: key.number,
                correct,
                reason,
            }
        })
        .collect()
}
