//! Practice mode: the choices of a practice attempt, the soft clock, which questions a selection
//! keeps and which questions a scope of `reveal` names. Pure: no clock, no database.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use time::OffsetDateTime;

use super::snapshot::{GroupOrder, Question, Snapshot};

pub const TIMER_MIN_MS: i64 = 60_000;
pub const TIMER_MAX_MS: i64 = 14_400_000;
pub const MAX_POSITIONS: usize = 50;

pub const FLAG_RETAKE: &str = "RETAKE";
pub const FLAG_GROUP_SELECTION: &str = "GROUP_SELECTION";

/// When the app shows correct or wrong. A preference of the learner: the server stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    AfterGroup,
    AfterQuestion,
    AtEnd,
}

impl Reveal {
    pub fn as_str(self) -> &'static str {
        match self {
            Reveal::AfterGroup => "after_group",
            Reveal::AfterQuestion => "after_question",
            Reveal::AtEnd => "at_end",
        }
    }

    pub fn parse(text: &str) -> Option<Reveal> {
        [Reveal::AfterGroup, Reveal::AfterQuestion, Reveal::AtEnd]
            .into_iter()
            .find(|reveal| reveal.as_str() == text)
    }
}

/// `{reveal, timer_ms?}` as stored in `attempts.practice_options`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub reveal: Reveal,
    pub timer_ms: Option<i32>,
}

impl Options {
    pub fn to_value(self) -> Value {
        let mut value = json!({"reveal": self.reveal.as_str()});
        if let (Some(timer), Some(map)) = (self.timer_ms, value.as_object_mut()) {
            map.insert("timer_ms".to_owned(), json!(timer));
        }
        value
    }

    pub fn from_value(value: &Value) -> Options {
        Options {
            reveal: value
                .get("reveal")
                .and_then(Value::as_str)
                .and_then(Reveal::parse)
                .unwrap_or(Reveal::AfterGroup),
            timer_ms: value
                .get("timer_ms")
                .and_then(Value::as_i64)
                .and_then(|timer| i32::try_from(timer).ok()),
        }
    }
}

/// Time left on the soft clock. It reaches zero and stays there; it closes nothing.
pub fn remaining_ms(timer_ms: i32, started_at: OffsetDateTime, now: OffsetDateTime) -> i32 {
    let elapsed = (now - started_at).whole_milliseconds().max(0);
    let left = (i128::from(timer_ms) - elapsed).max(0);
    i32::try_from(left).unwrap_or(0)
}

/// What a `reveal` call names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Question(u32),
    Group(u32),
    All,
}

/// The questions a scope names, in number order. `None` when the attempt has no such question
/// or group.
pub fn scope_questions(snapshot: &Snapshot, scope: Scope) -> Option<Vec<&Question>> {
    let mut found: Vec<&Question> = match scope {
        Scope::All => snapshot.questions.iter().collect(),
        Scope::Question(number) => snapshot
            .questions
            .iter()
            .filter(|question| question.number == number)
            .collect(),
        Scope::Group(position) => {
            let known = snapshot
                .question_groups
                .as_ref()
                .is_some_and(|groups| groups.iter().any(|group| group.position == position));
            if !known {
                return None;
            }
            snapshot
                .questions
                .iter()
                .filter(|question| question.question_group == Some(position))
                .collect()
        }
    };
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|question| question.number);
    Some(found)
}

/// The numbers of the questions of the chosen groups. `None` when a position is not a group
/// of the snapshot, or the choice keeps no question.
fn numbers_of_groups(snapshot: &Snapshot, positions: &[u32]) -> Option<BTreeSet<u32>> {
    let groups = snapshot.question_groups.as_ref()?;
    if positions
        .iter()
        .any(|position| !groups.iter().any(|group| group.position == *position))
    {
        return None;
    }
    let numbers: BTreeSet<u32> = snapshot
        .questions
        .iter()
        .filter(|question| {
            question
                .question_group
                .is_some_and(|position| positions.contains(&position))
        })
        .map(|question| question.number)
        .collect();
    (!numbers.is_empty()).then_some(numbers)
}

/// The section reduced to the questions in `keep`, plus every question of an "in either order"
/// group that one of them belongs to (so scoring stays valid). Audio and parts are kept whole;
/// `question_groups` keeps the chosen positions and every group a kept question belongs to.
fn subset(snapshot: &Snapshot, keep: &BTreeSet<u32>, positions: &[u32]) -> Snapshot {
    let mut numbers = keep.clone();
    for question in &snapshot.questions {
        if !keep.contains(&question.number) {
            continue;
        }
        if let Some(group) = &question.group
            && group.order == Some(GroupOrder::Any)
        {
            numbers.extend(group.questions.iter().copied());
        }
    }
    let questions: Vec<Question> = snapshot
        .questions
        .iter()
        .filter(|question| numbers.contains(&question.number))
        .cloned()
        .collect();
    let used: BTreeSet<u32> = questions
        .iter()
        .filter_map(|question| question.question_group)
        .chain(positions.iter().copied())
        .collect();
    let question_groups = snapshot.question_groups.as_ref().map(|groups| {
        groups
            .iter()
            .filter(|group| used.contains(&group.position))
            .cloned()
            .collect()
    });
    Snapshot {
        questions,
        question_groups,
        ..snapshot.clone()
    }
}

/// The snapshot of a practice attempt of chosen question groups. `None` when a position is
/// unknown, the snapshot has no groups, or the choice keeps no question.
pub fn select_groups(snapshot: &Snapshot, positions: &[u32]) -> Option<Snapshot> {
    let keep = numbers_of_groups(snapshot, positions)?;
    Some(subset(snapshot, &keep, positions))
}

/// Was the question scored? A question that has no key in the grade was never scored.
pub fn is_scored(item: &Value) -> bool {
    item.get("group").is_some()
        || item
            .get("accepted")
            .and_then(Value::as_array)
            .is_some_and(|accepted| !accepted.is_empty())
}

/// Does the saved value count as an answer? A cleared or blank value does not.
pub fn has_answer(value: &Value) -> bool {
    match value {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(items) => items
            .iter()
            .any(|item| item.as_str().is_some_and(|text| !text.trim().is_empty())),
        _ => false,
    }
}

/// The numbers of the questions a grade marked wrong (a blank counts as wrong). A question that
/// has no key in the grade is not wrong, it was never scored.
pub fn wrong_numbers(items: &Value) -> BTreeSet<u32> {
    let Some(items) = items.as_array() else {
        return BTreeSet::new();
    };
    items
        .iter()
        .filter(|item| item.get("correct").and_then(Value::as_bool) == Some(false))
        .filter(|item| is_scored(item))
        .filter_map(|item| item.get("number").and_then(Value::as_u64))
        .filter_map(|number| u32::try_from(number).ok())
        .collect()
}

/// The snapshot of a retake of the wrong questions, and the numbers it keeps. `None` when
/// nothing was wrong.
pub fn retake_wrong(snapshot: &Snapshot, wrong: &BTreeSet<u32>) -> Option<(Snapshot, Vec<u32>)> {
    let in_snapshot: BTreeSet<u32> = snapshot
        .questions
        .iter()
        .map(|question| question.number)
        .filter(|number| wrong.contains(number))
        .collect();
    if in_snapshot.is_empty() {
        return None;
    }
    let reduced = subset(snapshot, &in_snapshot, &[]);
    let numbers = reduced
        .questions
        .iter()
        .map(|question| question.number)
        .collect();
    Some((reduced, numbers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f02_r02_the_soft_clock_reaches_zero_and_stays() {
        let start = OffsetDateTime::UNIX_EPOCH;
        assert_eq!(remaining_ms(60_000, start, start), 60_000);
        assert_eq!(
            remaining_ms(60_000, start, start + time::Duration::seconds(10)),
            50_000
        );
        assert_eq!(
            remaining_ms(60_000, start, start + time::Duration::minutes(10)),
            0
        );
        assert_eq!(
            remaining_ms(60_000, start, start - time::Duration::seconds(5)),
            60_000
        );
    }

    #[test]
    fn options_round_trip() {
        let options = Options {
            reveal: Reveal::AtEnd,
            timer_ms: Some(90_000),
        };
        assert_eq!(Options::from_value(&options.to_value()), options);
        let plain = Options {
            reveal: Reveal::AfterGroup,
            timer_ms: None,
        };
        assert_eq!(plain.to_value(), json!({"reveal": "after_group"}));
        assert_eq!(Options::from_value(&plain.to_value()), plain);
    }

    #[test]
    fn f02_r10_wrong_numbers_count_blanks_and_skip_unscored() {
        let items = json!([
            {"number": 1, "correct": true, "accepted": ["a"]},
            {"number": 2, "correct": false, "accepted": ["b"]},
            {"number": 3, "correct": false, "accepted": []},
            {"number": 4, "correct": false, "accepted": ["x"], "given": null},
        ]);
        assert_eq!(
            wrong_numbers(&items),
            BTreeSet::from([2, 4]),
            "an item with no key is not wrong"
        );
    }
}
