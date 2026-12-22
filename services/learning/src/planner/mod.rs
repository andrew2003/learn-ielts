//! The rules that make a learner's study session of the day (F10-R02, R05, R06). Pure: no
//! database, no clock, no random number, no id. The same input gives the same session. The
//! caller reads the records, calls [`rules::plan`] and stores what it returns.

use serde_json::{Map, Value, json};

pub mod rules;
pub mod shifts;
pub mod study_plan;

/// Most items in a session.
pub const MAX_ITEMS: usize = 20;
/// A skill with no item for this many days is put first.
pub const SKILL_WINDOW_DAYS: i64 = 6;
/// The window of "repeated errors", in days of the learner.
pub const ERROR_DAYS: i64 = 7;

/// The codes of a reason this service gives. The client writes the text.
pub const REASON_CODES: [&str; 13] = [
    "REVIEW_DUE",
    "REPEATED_ERROR",
    "NEXT_TOPIC",
    "WEAK_SKILL",
    "SKILL_NOT_SEEN",
    "LIGHT_AFTER_BREAK",
    "EXAM_SOON",
    "ADDED_BY_YOU",
    "GAP_TO_TARGET",
    "BELOW_BAND_4",
    "NO_BANDS",
    "TARGET_FAR",
    "NEXT_PART",
];

/// Why something is proposed: a code and the numbers and names the text needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    pub code: &'static str,
    pub count: Option<i64>,
    pub days: Option<i64>,
    pub error_code: Option<String>,
    pub skill: Option<String>,
    pub topic_code: Option<String>,
}

impl Reason {
    fn bare(code: &'static str) -> Self {
        Self {
            code,
            count: None,
            days: None,
            error_code: None,
            skill: None,
            topic_code: None,
        }
    }

    pub fn review_due(count: i64, topic_code: Option<String>) -> Self {
        Self {
            count: Some(count),
            topic_code,
            ..Self::bare("REVIEW_DUE")
        }
    }

    pub fn repeated_error(
        count: i64,
        error_code: Option<String>,
        topic_code: Option<String>,
    ) -> Self {
        Self {
            count: Some(count),
            days: Some(ERROR_DAYS),
            error_code,
            topic_code,
            ..Self::bare("REPEATED_ERROR")
        }
    }

    pub fn next_topic(topic_code: &str) -> Self {
        Self {
            topic_code: Some(topic_code.to_owned()),
            ..Self::bare("NEXT_TOPIC")
        }
    }

    pub fn weak_skill(skill: &str) -> Self {
        Self {
            skill: Some(skill.to_owned()),
            ..Self::bare("WEAK_SKILL")
        }
    }

    pub fn skill_not_seen(skill: &str, days: i64) -> Self {
        Self {
            skill: Some(skill.to_owned()),
            days: Some(days),
            ..Self::bare("SKILL_NOT_SEEN")
        }
    }

    pub fn light_after_break(days: i64) -> Self {
        Self {
            days: Some(days),
            ..Self::bare("LIGHT_AFTER_BREAK")
        }
    }

    pub fn added_by_you() -> Self {
        Self::bare("ADDED_BY_YOU")
    }

    pub fn exam_soon(days: i64) -> Self {
        Self {
            days: Some(days),
            ..Self::bare("EXAM_SOON")
        }
    }

    /// `skill` only when the gap was read from the bands of one skill.
    pub fn gap_to_target(skill: Option<&str>) -> Self {
        Self {
            skill: skill.map(str::to_owned),
            ..Self::bare("GAP_TO_TARGET")
        }
    }

    pub fn below_band_4() -> Self {
        Self::bare("BELOW_BAND_4")
    }

    pub fn no_bands() -> Self {
        Self::bare("NO_BANDS")
    }

    pub fn target_far() -> Self {
        Self::bare("TARGET_FAR")
    }

    pub fn next_part(skill: &str) -> Self {
        Self {
            skill: Some(skill.to_owned()),
            ..Self::bare("NEXT_PART")
        }
    }

    /// `{code, params}` as the contract has it; only the params that are set.
    pub fn to_json(&self) -> Value {
        let mut params = Map::new();
        if let Some(count) = self.count {
            params.insert("count".to_owned(), json!(count));
        }
        if let Some(days) = self.days {
            params.insert("days".to_owned(), json!(days));
        }
        if let Some(code) = &self.error_code {
            params.insert("error_code".to_owned(), json!(code));
        }
        if let Some(skill) = &self.skill {
            params.insert("skill".to_owned(), json!(skill));
        }
        if let Some(topic) = &self.topic_code {
            params.insert("topic_code".to_owned(), json!(topic));
        }
        json!({"code": self.code, "params": params})
    }

    /// Reads what `to_json` wrote; `None` for a code this service does not give.
    pub fn from_json(value: &Value) -> Option<Self> {
        let code = value.get("code")?.as_str()?;
        let code = REASON_CODES.iter().find(|known| **known == code)?;
        let params = value.get("params")?.as_object()?;
        let text = |name: &str| params.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            code,
            count: params.get("count").and_then(Value::as_i64),
            days: params.get("days").and_then(Value::as_i64),
            error_code: text("error_code"),
            skill: text("skill"),
            topic_code: text("topic_code"),
        })
    }

    /// Whether the params the text of this code needs are all there.
    pub fn is_complete(&self) -> bool {
        match self.code {
            "REVIEW_DUE" => self.count.is_some(),
            "REPEATED_ERROR" => self.count.is_some() && self.days.is_some(),
            "NEXT_TOPIC" => self.topic_code.is_some(),
            "WEAK_SKILL" => self.skill.is_some(),
            "SKILL_NOT_SEEN" => self.skill.is_some() && self.days.is_some(),
            "LIGHT_AFTER_BREAK" | "EXAM_SOON" => self.days.is_some(),
            "NEXT_PART" => self.skill.is_some(),
            "ADDED_BY_YOU" | "GAP_TO_TARGET" | "BELOW_BAND_4" | "NO_BANDS" | "TARGET_FAR" => true,
            _ => false,
        }
    }
}

/// What a session item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    VocabReview,
    GrammarLesson,
    GrammarReview,
    ErrorFix,
    ListeningGuided,
    ListeningExercise,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VocabReview => "vocab_review",
            Self::GrammarLesson => "grammar_lesson",
            Self::GrammarReview => "grammar_review",
            Self::ErrorFix => "error_fix",
            Self::ListeningGuided => "listening_guided",
            Self::ListeningExercise => "listening_exercise",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "vocab_review" => Some(Self::VocabReview),
            "grammar_lesson" => Some(Self::GrammarLesson),
            "grammar_review" => Some(Self::GrammarReview),
            "error_fix" => Some(Self::ErrorFix),
            "listening_guided" => Some(Self::ListeningGuided),
            "listening_exercise" => Some(Self::ListeningExercise),
            _ => None,
        }
    }

    pub fn is_review(self) -> bool {
        matches!(self, Self::VocabReview | Self::GrammarReview)
    }
}

/// What makes two items "the same": one learner never sees the same thing twice in a session.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemKey {
    pub kind: Kind,
    pub topic_code: Option<String>,
    pub pattern_id: Option<uuid::Uuid>,
    pub section_id: Option<uuid::Uuid>,
}

/// An error code has the shape `ABC-12`.
pub fn is_error_code(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 6
        && bytes[..3].iter().all(u8::is_ascii_uppercase)
        && bytes[3] == b'-'
        && bytes[4..].iter().all(u8::is_ascii_digit)
}
