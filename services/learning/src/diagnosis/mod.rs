//! Suggesting a cause for a wrong answer, from the seven steps of F03-R22.
//!
//! Pure rules: no database, no clock, no input or output, no model, nothing logged. The learner
//! has the last word: a suggestion is only a suggestion, and where the evidence is missing the
//! answer is `NoSuggestion` and not a guess. `CARELESS` is chosen by the learner alone; no rule
//! produces it. The rules cover Listening and Reading types; for any other type they do not
//! suggest.

pub mod keywords;
mod spelling;

use common::taxonomy::{Cause, QuestionType, Skill};
use serde::Deserialize;

/// Keywords the learner is asked about: at most three (F03-R10).
pub const MAX_KEYWORDS: usize = 3;
/// Replays after which a wrong answer with every keyword known is called "not heard" (step 5).
pub const REPLAYS_FOR_NOT_HEARD: u32 = 2;

/// What the learner wrote.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Given {
    Blank,
    Text(String),
    /// The chosen letters; a pair question gives two.
    Choices(Vec<String>),
}

/// What is known about the passage that could have led the learner astray (from the import's
/// trap marks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrapFact {
    /// No mark, or a weak one: no hint (F03-R17).
    #[default]
    Unknown,
    ChosenOptionHasConfidentTrap(bool),
}

/// One of the words the learner was asked about.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KeywordCheck {
    pub word: String,
    /// `None`: not asked.
    pub known: Option<bool>,
}

/// The learner's answer to "did you not hear it in time, or not know it?".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlankAnswer {
    NotInTime,
    DidNotKnow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosisInput {
    pub question_type: QuestionType,
    pub given: Given,
    /// Every accepted answer; for a choice type the correct letters.
    pub correct: Vec<String>,
    /// The exam was interrupted while this question was open.
    pub interrupted: bool,
    /// The learner marked the answer "I guessed".
    pub guessed: bool,
    /// The section has an evidence sentence and a transcript.
    pub has_evidence: bool,
    pub trap: TrapFact,
    pub keywords: Vec<KeywordCheck>,
    pub blank_answer: Option<BlankAnswer>,
    pub replays: u32,
    /// The learner answered again after listening again: `Some(true)` right, `Some(false)`
    /// wrong, `None` not asked or no evidence.
    pub after_replay: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcludedReason {
    /// An answer marked "I guessed" is not an error (F03-R10).
    Guessed,
    /// A blank answer while the exam was interrupted (F09-R05).
    InterruptedBlank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    High,
    Medium,
}

/// Why a cause is suggested. `as_str` is the key of the text the screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    NearMissSpelling,
    SuffixOnly,
    TrapPassage,
    KeywordUnknown,
    ReplayedStillWrong,
    CorrectAfterReplay,
    BlankNotInTime,
}

impl Why {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NearMissSpelling => "NEAR_MISS_SPELLING",
            Self::SuffixOnly => "SUFFIX_ONLY",
            Self::TrapPassage => "TRAP_PASSAGE",
            Self::KeywordUnknown => "KEYWORD_UNKNOWN",
            Self::ReplayedStillWrong => "REPLAYED_STILL_WRONG",
            Self::CorrectAfterReplay => "CORRECT_AFTER_REPLAY",
            Self::BlankNotInTime => "BLANK_NOT_IN_TIME",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Diagnosis {
    /// Not an error: it does not go into the log.
    Excluded(ExcludedReason),
    /// Blank answer: the learner is asked whether the time ran out or the word was unknown.
    AskBlankReason,
    Suggest {
        cause: Cause,
        confidence: Confidence,
        why: Why,
    },
    /// The learner chooses.
    NoSuggestion,
}

fn suggest(cause: Cause, confidence: Confidence, why: Why) -> Diagnosis {
    Diagnosis::Suggest {
        cause,
        confidence,
        why,
    }
}

/// Answers that are letters, not words: a near miss in spelling means nothing there.
fn is_choice_type(kind: QuestionType) -> bool {
    matches!(
        kind,
        QuestionType::ListeningMultipleChoice
            | QuestionType::ListeningMultipleChoiceMany
            | QuestionType::ListeningMatching
            | QuestionType::ListeningMapLabelling
            | QuestionType::ListeningDiagramLabelling
            | QuestionType::ReadingMultipleChoice
            | QuestionType::ReadingTrueFalseNotGiven
            | QuestionType::ReadingYesNoNotGiven
            | QuestionType::ReadingMatchingHeadings
            | QuestionType::ReadingMatchingInformation
            | QuestionType::ReadingMatchingFeatures
            | QuestionType::ReadingMatchingSentenceEndings
    )
}

/// The first step that fits wins. Steps 0 to 7 are those of F03-R22.
pub fn diagnose(input: &DiagnosisInput) -> Diagnosis {
    let blank = input.given == Given::Blank;
    // 0. Not an error at all.
    if input.guessed {
        return Diagnosis::Excluded(ExcludedReason::Guessed);
    }
    if blank && input.interrupted {
        return Diagnosis::Excluded(ExcludedReason::InterruptedBlank);
    }
    if !matches!(
        input.question_type.skill(),
        Skill::Listening | Skill::Reading
    ) {
        return Diagnosis::NoSuggestion;
    }
    // 1. Spelling or plural: needs no evidence from the section.
    if let (Given::Text(text), false) = (&input.given, is_choice_type(input.question_type)) {
        let given = spelling::normalise(text);
        if input
            .correct
            .iter()
            .any(|answer| spelling::normalise(answer) == given)
        {
            return Diagnosis::NoSuggestion;
        }
        if let Some((confidence, why)) = spelling::best_match(&input.correct, &given) {
            return suggest(Cause::Spelling, confidence, why);
        }
    }
    // 2. A trap in the passage that the learner fell into.
    if input.trap == TrapFact::ChosenOptionHasConfidentTrap(true) {
        return suggest(Cause::Trap, Confidence::High, Why::TrapPassage);
    }
    // 3. A blank answer.
    if blank {
        match input.blank_answer {
            None => return Diagnosis::AskBlankReason,
            Some(BlankAnswer::NotInTime) => {
                return suggest(Cause::NotInTime, Confidence::High, Why::BlankNotInTime);
            }
            Some(BlankAnswer::DidNotKnow) => {}
        }
    }
    // Without the evidence sentence and the transcript nothing below can be checked.
    if !input.has_evidence {
        return Diagnosis::NoSuggestion;
    }
    let keywords = &input.keywords[..input.keywords.len().min(MAX_KEYWORDS)];
    // 4. A keyword the learner did not know.
    if keywords.iter().any(|keyword| keyword.known == Some(false)) {
        return suggest(Cause::UnknownWord, Confidence::High, Why::KeywordUnknown);
    }
    // 5. Every keyword known, and still wrong after listening again.
    let all_known =
        !keywords.is_empty() && keywords.iter().all(|keyword| keyword.known == Some(true));
    if all_known && input.replays >= REPLAYS_FOR_NOT_HEARD && input.after_replay == Some(false) {
        return suggest(Cause::NotHeard, Confidence::Medium, Why::ReplayedStillWrong);
    }
    // 6. Right after listening again: the speech was too fast the first time.
    if input.after_replay == Some(true) {
        return suggest(Cause::TooFast, Confidence::Medium, Why::CorrectAfterReplay);
    }
    // 7. The learner picks.
    Diagnosis::NoSuggestion
}
