//! The fixed lists of the product: causes of a wrong answer, grammar error code groups,
//! question types, topics, Listening settings and accents. They are code, not data: a change is
//! a new `TAXONOMY_VERSION`, and a code that was issued stays valid.
//!
//! Services use these lists and never keep their own copy; the web gets them from the API.

mod cause;
mod code;
mod macros;
mod question_type;
mod resolve;
mod skill;
mod topic;

use serde::Serialize;

pub use cause::Cause;
pub use code::{ErrorCode, ErrorCodeGroup};
pub use question_type::QuestionType;
pub use resolve::{
    MAX_LABEL_CHARS, Resolved, resolve_cause, resolve_error_code, resolve_question_type,
    resolve_topic,
};
pub use skill::Skill;
pub use topic::{Accent, ListeningContext, Topic};

pub const TAXONOMY_VERSION: u32 = 1;

/// One list per skill.
#[derive(Debug, Clone, Serialize)]
pub struct BySkill<T> {
    pub listening: Vec<T>,
    pub reading: Vec<T>,
    pub writing: Vec<T>,
    pub speaking: Vec<T>,
}

impl<T> BySkill<T> {
    fn build(mut list: impl FnMut(Skill) -> Vec<T>) -> Self {
        Self {
            listening: list(Skill::Listening),
            reading: list(Skill::Reading),
            writing: list(Skill::Writing),
            speaking: list(Skill::Speaking),
        }
    }
}

/// Every list, with its version, ready to serve.
#[derive(Debug, Clone, Serialize)]
pub struct Taxonomy {
    pub version: u32,
    pub skills: Vec<Skill>,
    pub causes: BySkill<Cause>,
    pub error_code_groups: Vec<ErrorCodeGroup>,
    pub question_types: BySkill<QuestionType>,
    pub topics: Vec<Topic>,
    pub listening_contexts: Vec<ListeningContext>,
    pub accents: Vec<Accent>,
}

impl Taxonomy {
    pub fn current() -> Self {
        Self {
            version: TAXONOMY_VERSION,
            skills: Skill::ALL.to_vec(),
            causes: BySkill::build(|skill| Cause::for_skill(skill).to_vec()),
            error_code_groups: ErrorCodeGroup::ALL.to_vec(),
            question_types: BySkill::build(|skill| QuestionType::for_skill(skill).collect()),
            topics: Topic::ALL.to_vec(),
            listening_contexts: ListeningContext::ALL.to_vec(),
            accents: Accent::ALL.to_vec(),
        }
    }
}
