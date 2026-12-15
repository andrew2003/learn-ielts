//! Turning a free label (from an AI model or an import) into a member of a fixed list.
//!
//! A label from a **user** is not resolved here: the API parses it strictly with `parse` and
//! answers 422 when it is unknown. These functions are for machine output only, which must be
//! kept (never dropped) and marked for a human to look at.

use super::cause::Cause;
use super::code::ErrorCode;
use super::question_type::QuestionType;
use super::skill::Skill;
use super::topic::Topic;

/// Longest label that can be known; anything longer is unknown without being looked at.
pub const MAX_LABEL_CHARS: usize = 64;

/// The answer of a `resolve_*` function. `needs_check` is true when the label was not on the
/// list and `value` is the fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved<T> {
    pub value: T,
    pub needs_check: bool,
}

impl<T> Resolved<T> {
    fn known(value: T) -> Self {
        Self {
            value,
            needs_check: false,
        }
    }

    fn fallback(value: T) -> Self {
        Self {
            value,
            needs_check: true,
        }
    }
}

/// Trimmed label, or `None` when empty or too long.
fn usable(label: &str) -> Option<&str> {
    let trimmed = label.trim();
    let length = trimmed.chars().count();
    (1..=MAX_LABEL_CHARS).contains(&length).then_some(trimmed)
}

/// `Trap`, `trap`, `TRAP` and `not heard` / `not-heard` become `TRAP`, `NOT_HEARD`.
fn as_upper_code(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if c == '-' || c == ' ' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect()
}

fn as_slug(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if c == '-' || c == ' ' {
                '_'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// A cause of this skill, or `NEEDS_CHECK`. A cause that exists but belongs to another skill
/// (`TRAP` for Writing) is unknown for this one. The machine never answers `OTHER`.
pub fn resolve_cause(skill: Skill, label: &str) -> Resolved<Cause> {
    usable(label)
        .and_then(|text| Cause::parse(&as_upper_code(text)))
        .filter(|cause| Cause::for_skill(skill).contains(cause))
        .map_or(Resolved::fallback(Cause::NeedsCheck), Resolved::known)
}

/// A type of this skill, or `None` with `needs_check`: there is no "other" type, so the caller
/// keeps the question and stores the flag `NEEDS_CHECK`.
pub fn resolve_question_type(skill: Skill, label: &str) -> Resolved<Option<QuestionType>> {
    match usable(label).and_then(|text| QuestionType::parse(skill, &as_slug(text))) {
        Some(kind) => Resolved::known(Some(kind)),
        None => Resolved::fallback(None),
    }
}

/// A topic, or `general`.
pub fn resolve_topic(label: &str) -> Resolved<Topic> {
    usable(label)
        .and_then(|text| Topic::parse(&as_slug(text)))
        .map_or(Resolved::fallback(Topic::General), Resolved::known)
}

/// A grammar error code, or `OTH-00`.
pub fn resolve_error_code(label: &str) -> Resolved<ErrorCode> {
    usable(label)
        .and_then(|text| ErrorCode::parse(&text.to_ascii_uppercase()))
        .map_or(Resolved::fallback(ErrorCode::FALLBACK), Resolved::known)
}
