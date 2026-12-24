//! Rules of the review of shared tests (F14-R01): what may be offered, how reports rank and
//! the limits of the calls.

use time::Duration;

/// How long a claim of a moderator stays live.
pub const CLAIM_TTL: Duration = Duration::minutes(15);
pub const REPORT_LIMIT: i64 = 20;
pub const REPORT_WINDOW: Duration = Duration::hours(24);
pub const MAX_DETAIL_CHARS: usize = 1000;
pub const MAX_SUGGESTIONS: usize = 10;
pub const MAX_SUGGESTION_CHARS: usize = 200;
/// Also the limit of a takedown reason.
pub const MAX_REASON_CHARS: usize = 500;
/// A test has four sections; a little room is left.
pub const MAX_SEEN_VERSIONS: usize = 8;
/// Reports shown with one item, oldest first.
pub const MAX_SHOWN_REPORTS: i64 = 100;
/// From this many different people a reported question moves up the queue.
const PEOPLE_WHO_RAISE_A_QUESTION: i64 = 3;

pub const COPYRIGHT_PRIORITY: i16 = 1;
pub const AGREED_QUESTION_PRIORITY: i16 = 2;
pub const CONTRIBUTION_PRIORITY: i16 = 3;
pub const REPORT_PRIORITY: i16 = 4;

/// Publisher marks that block sharing (F01-R19). Reviewers catch the rest.
const PUBLISHERS: [&str; 9] = [
    "cambridge",
    "collins",
    "barron",
    "kaplan",
    "pearson",
    "oxford",
    "macmillan",
    "mcgraw",
    "idp",
];
const PUBLISHER_PHRASE: [&str; 2] = ["british", "council"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Private,
    Contribute,
}

impl Visibility {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "private" => Some(Self::Private),
            "contribute" => Some(Self::Contribute),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Contribute => "contribute",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Contribution,
    Report,
}

impl ItemKind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "contribution" => Some(Self::Contribution),
            "report" => Some(Self::Report),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contribution => "contribution",
            Self::Report => "report",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetType {
    Test,
    Question,
}

impl TargetType {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "test" => Some(Self::Test),
            "question" => Some(Self::Question),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Question => "question",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportReason {
    Copyright,
    WrongAnswer,
    WrongContent,
    BadAudio,
    Other,
}

impl ReportReason {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "copyright" => Some(Self::Copyright),
            "wrong_answer" => Some(Self::WrongAnswer),
            "wrong_content" => Some(Self::WrongContent),
            "bad_audio" => Some(Self::BadAudio),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copyright => "copyright",
            Self::WrongAnswer => "wrong_answer",
            Self::WrongContent => "wrong_content",
            Self::BadAudio => "bad_audio",
            Self::Other => "other",
        }
    }
}

/// What a moderator decides about an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Approve,
    Return,
    Reject,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Return => "return",
            Self::Reject => "reject",
        }
    }

    /// The state the item ends in.
    pub fn state(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Return => "returned",
            Self::Reject => "rejected",
        }
    }
}

/// The place in the queue of the reports about one target.
pub fn report_priority(has_copyright: bool, target: TargetType, people: i64) -> i16 {
    if has_copyright {
        COPYRIGHT_PRIORITY
    } else if target == TargetType::Question && people >= PEOPLE_WHO_RAISE_A_QUESTION {
        AGREED_QUESTION_PRIORITY
    } else {
        REPORT_PRIORITY
    }
}

/// Whether a title or file name holds a publisher mark as a whole word. Every character that is
/// not a letter or digit ends a word, so `Cambridge_18.pdf` and `Barron's` match.
pub fn names_publisher(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.iter().any(|word| PUBLISHERS.contains(word))
        || words.windows(2).any(|pair| pair == PUBLISHER_PHRASE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r19_publisher_marks_are_whole_words_in_any_case() {
        for text in [
            "Cambridge IELTS 18",
            "CAMBRIDGE_18.pdf",
            "collins-listening",
            "Barron's IELTS",
            "Barron\u{2019}s",
            "kaplan.pdf",
            "My Pearson test",
            "Oxford's",
            "(Macmillan)",
            "McGraw-Hill",
            "British Council mocks",
            "british_council",
            "IDP sample",
        ] {
            assert!(names_publisher(text), "{text}");
        }
        for text in [
            "Pearsonal notes",
            "Oxfordshire trip",
            "rapid test",
            "British food and council tax",
            "council of the British",
            "",
            "Test 1.pdf",
        ] {
            assert!(!names_publisher(text), "{text}");
        }
    }

    #[test]
    fn f14_r01_reports_rank_copyright_then_three_people_on_a_question() {
        use TargetType::{Question, Test};
        for (copyright, target, people, priority) in [
            (true, Test, 1, 1),
            (true, Question, 3, 1),
            (false, Question, 3, 2),
            (false, Question, 4, 2),
            (false, Question, 2, 4),
            (false, Test, 3, 4),
        ] {
            assert_eq!(
                report_priority(copyright, target, people),
                priority,
                "{copyright} {target:?} {people}"
            );
        }
    }
}
