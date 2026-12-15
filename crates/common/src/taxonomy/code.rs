use std::fmt;

use serde::{Deserialize, Serialize};

use super::macros::code_enum;

code_enum! {
    /// Group of a grammar error code (F08, error code groups). A code is `ABC-NN`.
    ErrorCodeGroup {
        Article => "ART",
        Number => "NUM",
        Tense => "TEN",
        SubjectVerb => "SVA",
        Preposition => "PRE",
        WordForm => "WFO",
        WordOrder => "WOR",
        Clause => "CLA",
        Conjunction => "CON",
        Passive => "PAS",
        Modal => "MOD",
        Comparison => "CMP",
        Punctuation => "PUN",
        Spelling => "SPE",
        Collocation => "COL",
        Register => "REG",
        Other => "OTH",
    }
}

/// A grammar error code, `ABC-NN`: a group and a number from 01 to 99. `OTH-00` is the code of
/// an error that belongs to no grammar topic and the fallback of [`super::resolve_error_code`].
/// Codes that were issued are never removed, so an old code stays valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ErrorCode {
    group: ErrorCodeGroup,
    number: u8,
}

impl ErrorCode {
    /// `OTH-00`.
    pub const FALLBACK: ErrorCode = ErrorCode {
        group: ErrorCodeGroup::Other,
        number: 0,
    };

    pub fn new(group: ErrorCodeGroup, number: u8) -> Option<Self> {
        match number {
            1..=99 => Some(Self { group, number }),
            0 if group == ErrorCodeGroup::Other => Some(Self { group, number }),
            _ => None,
        }
    }

    pub fn group(self) -> ErrorCodeGroup {
        self.group
    }

    pub fn number(self) -> u8 {
        self.number
    }

    /// Exact `ABC-NN`: upper-case group, a dash, two digits.
    pub fn parse(text: &str) -> Option<Self> {
        let (group, digits) = text.split_once('-')?;
        if digits.len() != 2 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let number: u8 = digits.parse().ok()?;
        Self::new(ErrorCodeGroup::parse(group)?, number)
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{:02}", self.group.as_str(), self.number)
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a known ErrorCode"))
    }
}
