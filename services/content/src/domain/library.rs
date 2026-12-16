//! What a finished test shows about itself: labels, whether a section is complete and whether
//! it may be taken as an exam (F01-R05).

use uuid::Uuid;

use super::labels::Classification;
use super::tree::{QUESTIONS_PER_EXAM_SECTION, Skill};

/// Days a deleted test stays in the trash and can be restored (F01-R31).
pub const TRASH_DAYS: i64 = 30;
/// Days after which a draft that nobody touched is asked about, never deleted (F01-R31).
pub const STALE_DRAFT_DAYS: i64 = 90;

/// Counts that describe the newest complete version of one section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionFacts {
    pub section_id: Uuid,
    pub skill: Skill,
    pub total_questions: i32,
    /// Distinct question numbers from 1 to 40.
    pub numbered_questions: i32,
    /// Questions with no answer of any source.
    pub unanswered: i32,
    /// Questions whose only answer is the AI's.
    pub ai_only: i32,
    pub flagged: i32,
    /// Parts that have questions and neither an audio file nor an embedded video.
    pub parts_without_audio: i32,
    /// Parts that have questions, no audio file and an embedded video: they can be practised
    /// and are never an exam.
    pub embedded_parts: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    MissingQuestions,
    MissingAnswers,
    MissingAudio,
    EmbeddedAudio,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingQuestions => "MISSING_QUESTIONS",
            Self::MissingAnswers => "MISSING_ANSWERS",
            Self::MissingAudio => "MISSING_AUDIO",
            Self::EmbeddedAudio => "EMBEDDED_AUDIO",
        }
    }
}

/// Sections that are marked against an answer key.
pub fn bears_answers(skill: Skill) -> bool {
    matches!(skill, Skill::Listening | Skill::Reading)
}

/// Why the section cannot be taken as an exam. An AI answer counts as an answer (F01-R07).
pub fn reasons(facts: &SectionFacts) -> Vec<Reason> {
    let mut reasons = Vec::new();
    if missing_questions(facts) {
        reasons.push(Reason::MissingQuestions);
    }
    if bears_answers(facts.skill) && facts.unanswered > 0 {
        reasons.push(Reason::MissingAnswers);
    }
    if facts.skill == Skill::Listening && facts.parts_without_audio > 0 {
        reasons.push(Reason::MissingAudio);
    }
    if facts.skill == Skill::Listening && facts.embedded_parts > 0 {
        reasons.push(Reason::EmbeddedAudio);
    }
    reasons
}

fn missing_questions(facts: &SectionFacts) -> bool {
    match facts.skill.expected_questions() {
        Some(_) => facts.numbered_questions < QUESTIONS_PER_EXAM_SECTION,
        None => facts.total_questions == 0,
    }
}

/// A section is complete when no question is missing; answers and audio only decide the exam.
pub fn is_complete(facts: &SectionFacts) -> bool {
    !missing_questions(facts)
}

pub fn exam_allowed(facts: &SectionFacts) -> bool {
    reasons(facts).is_empty()
}

/// The labels of a test, in a fixed order: visibility, then what is missing or unchecked.
pub fn labels(visibility: &str, sections: &[SectionFacts]) -> Vec<&'static str> {
    let mut labels = vec![if visibility == "contribute" {
        "contribute"
    } else {
        "private"
    }];
    if sections.iter().any(|facts| !is_complete(facts)) {
        labels.push("incomplete");
    }
    if sections.iter().any(|facts| facts.ai_only > 0) {
        labels.push("ai_answers");
    }
    if sections.iter().any(|facts| facts.flagged > 0) {
        labels.push("needs_check");
    }
    labels
}

/// [`labels`] plus what the test is and whether the AI is still reading it: `ai_made` comes right
/// after the visibility, `classifying` at the end.
pub fn labels_with(
    visibility: &str,
    sections: &[SectionFacts],
    source_kind: &str,
    classification: Classification,
) -> Vec<&'static str> {
    let mut all = labels(visibility, sections);
    if source_kind == "ai_made" {
        // A lesson is short on purpose: it is never an exam, so "incomplete" says nothing.
        all.retain(|label| *label != "incomplete");
        all.insert(1, "ai_made");
    }
    if classification == Classification::Pending {
        all.push("classifying");
    }
    all
}

/// `%`, `_` and `\` are plain characters in a title search.
pub fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(skill: Skill) -> SectionFacts {
        SectionFacts {
            section_id: Uuid::nil(),
            skill,
            total_questions: 40,
            numbered_questions: 40,
            unanswered: 0,
            ai_only: 0,
            flagged: 0,
            parts_without_audio: 0,
            embedded_parts: 0,
        }
    }

    #[test]
    fn f01_r05_a_full_section_may_be_taken_as_an_exam() {
        let facts = full(Skill::Listening);
        assert!(reasons(&facts).is_empty());
        assert!(is_complete(&facts));
        assert!(exam_allowed(&facts));
        assert_eq!(labels("private", &[facts]), ["private"]);
    }

    #[test]
    fn f01_r05_reasons_follow_the_facts() {
        struct Case {
            name: &'static str,
            change: fn(&mut SectionFacts),
            reasons: &'static [&'static str],
            complete: bool,
        }
        let cases = [
            Case {
                name: "question 37 is missing",
                change: |f| {
                    f.numbered_questions = 39;
                    f.total_questions = 39;
                },
                reasons: &["MISSING_QUESTIONS"],
                complete: false,
            },
            Case {
                name: "a question has no answer",
                change: |f| f.unanswered = 2,
                reasons: &["MISSING_ANSWERS"],
                complete: true,
            },
            Case {
                name: "a part has no audio",
                change: |f| f.parts_without_audio = 1,
                reasons: &["MISSING_AUDIO"],
                complete: true,
            },
            Case {
                name: "a part is only a video",
                change: |f| f.embedded_parts = 1,
                reasons: &["EMBEDDED_AUDIO"],
                complete: true,
            },
            Case {
                name: "an AI answer is an answer",
                change: |f| f.ai_only = 5,
                reasons: &[],
                complete: true,
            },
            Case {
                name: "everything is missing",
                change: |f| {
                    f.numbered_questions = 0;
                    f.total_questions = 0;
                    f.unanswered = 3;
                    f.parts_without_audio = 4;
                },
                reasons: &["MISSING_QUESTIONS", "MISSING_ANSWERS", "MISSING_AUDIO"],
                complete: false,
            },
        ];
        for case in cases {
            let mut facts = full(Skill::Listening);
            (case.change)(&mut facts);
            let got: Vec<&str> = reasons(&facts).into_iter().map(Reason::as_str).collect();
            assert_eq!(got, case.reasons, "{}", case.name);
            assert_eq!(is_complete(&facts), case.complete, "{}", case.name);
            assert_eq!(
                exam_allowed(&facts),
                case.reasons.is_empty(),
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn f01_r05_reading_needs_answers_but_not_audio_and_writing_needs_one_task() {
        let mut reading = full(Skill::Reading);
        reading.parts_without_audio = 3;
        assert!(exam_allowed(&reading));
        reading.unanswered = 1;
        assert_eq!(reasons(&reading), [Reason::MissingAnswers]);

        let mut writing = full(Skill::Writing);
        writing.total_questions = 2;
        writing.numbered_questions = 2;
        writing.unanswered = 2;
        assert!(exam_allowed(&writing));
        writing.total_questions = 0;
        assert_eq!(reasons(&writing), [Reason::MissingQuestions]);
    }

    #[test]
    fn f01_r05_labels_are_in_a_fixed_order() {
        let mut listening = full(Skill::Listening);
        listening.numbered_questions = 39;
        listening.ai_only = 1;
        let mut reading = full(Skill::Reading);
        reading.flagged = 2;
        assert_eq!(
            labels("private", &[listening, reading]),
            ["private", "incomplete", "ai_answers", "needs_check"]
        );
        assert_eq!(
            labels("contribute", &[reading]),
            ["contribute", "needs_check"]
        );
        assert_eq!(labels("private", &[]), ["private"]);
    }

    #[test]
    fn f01_r20_an_ai_test_and_a_waiting_classification_show_in_the_labels() {
        let listening = full(Skill::Listening);
        assert_eq!(
            labels_with("private", &[listening], "ai_made", Classification::Pending),
            ["private", "ai_made", "classifying"]
        );
        assert_eq!(
            labels_with("private", &[listening], "official", Classification::Done),
            ["private"]
        );
    }

    #[test]
    fn like_patterns_are_escaped() {
        assert_eq!(escape_like("100%_a\\b"), "100\\%\\_a\\\\b");
        assert_eq!(escape_like("plain"), "plain");
    }
}
