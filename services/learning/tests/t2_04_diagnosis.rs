#![cfg(test)]

use std::collections::HashMap;

use common::taxonomy::{Cause, QuestionType, Skill};
use learning::diagnosis::{
    BlankAnswer, Confidence, Diagnosis, DiagnosisInput, ExcludedReason, Given, KeywordCheck,
    TrapFact, Why, diagnose,
};
use serde::Deserialize;

const CASES: &str = include_str!("data/diagnosis_cases.json");

fn default_skill() -> Skill {
    Skill::Listening
}

#[derive(Debug, Deserialize)]
struct Case {
    name: String,
    #[serde(default = "default_skill")]
    skill: Skill,
    question_type: String,
    given: Given,
    correct: Vec<String>,
    #[serde(default)]
    interrupted: bool,
    #[serde(default)]
    guessed: bool,
    has_evidence: bool,
    #[serde(default)]
    trap: TrapFact,
    #[serde(default)]
    keywords: Vec<KeywordCheck>,
    #[serde(default)]
    blank_answer: Option<BlankAnswer>,
    #[serde(default)]
    replays: u32,
    #[serde(default)]
    after_replay: Option<bool>,
    expect: String,
}

impl Case {
    fn input(&self) -> DiagnosisInput {
        let question_type = QuestionType::parse(self.skill, &self.question_type)
            .unwrap_or_else(|| panic!("{}: unknown question type", self.name));
        DiagnosisInput {
            question_type,
            given: self.given.clone(),
            correct: self.correct.clone(),
            interrupted: self.interrupted,
            guessed: self.guessed,
            has_evidence: self.has_evidence,
            trap: self.trap,
            keywords: self.keywords.clone(),
            blank_answer: self.blank_answer,
            replays: self.replays,
            after_replay: self.after_replay,
        }
    }
}

fn cases() -> Vec<Case> {
    serde_json::from_str(CASES).expect("diagnosis_cases.json is valid")
}

fn describe(diagnosis: Diagnosis) -> String {
    match diagnosis {
        Diagnosis::Excluded(ExcludedReason::Guessed) => "excluded:guessed".to_owned(),
        Diagnosis::Excluded(ExcludedReason::InterruptedBlank) => {
            "excluded:interrupted_blank".to_owned()
        }
        Diagnosis::AskBlankReason => "ask_blank_reason".to_owned(),
        Diagnosis::NoSuggestion => "no_suggestion".to_owned(),
        Diagnosis::Suggest {
            cause,
            confidence,
            why,
        } => {
            let level = match confidence {
                Confidence::High => "high",
                Confidence::Medium => "medium",
            };
            format!("suggest:{}:{level}:{}", cause.as_str(), why.as_str())
        }
    }
}

/// The step of F03-R22 an answer comes from.
fn step_of(expected: &str) -> u8 {
    match expected {
        text if text.starts_with("excluded:") => 0,
        "ask_blank_reason" => 3,
        "no_suggestion" => 7,
        text if text.starts_with("suggest:SPELLING") => 1,
        text if text.starts_with("suggest:TRAP") => 2,
        text if text.starts_with("suggest:NOT_IN_TIME") => 3,
        text if text.starts_with("suggest:UNKNOWN_WORD") => 4,
        text if text.starts_with("suggest:NOT_HEARD") => 5,
        text if text.starts_with("suggest:TOO_FAST") => 6,
        other => panic!("unknown expectation {other}"),
    }
}

#[test]
fn f03_r22_table_of_cases() {
    let all = cases();
    println!("{} diagnosis cases", all.len());
    let mut failures = Vec::new();
    for case in &all {
        let got = describe(diagnose(&case.input()));
        if got != case.expect {
            failures.push(format!(
                "{}: expected {}, got {got}",
                case.name, case.expect
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn f03_r22_the_data_file_is_big_enough_and_covers_every_step() {
    let all = cases();
    assert!(all.len() >= 30, "{} cases", all.len());
    let mut names: Vec<&str> = all.iter().map(|case| case.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), all.len(), "case names must be unique");
    let mut per_step: HashMap<u8, usize> = HashMap::new();
    for case in &all {
        *per_step.entry(step_of(&case.expect)).or_default() += 1;
    }
    for step in 0..=7u8 {
        assert!(
            per_step.get(&step).copied().unwrap_or(0) >= 2,
            "step {step} has {:?} cases",
            per_step.get(&step)
        );
    }
}

fn base() -> DiagnosisInput {
    DiagnosisInput {
        question_type: QuestionType::ListeningShortAnswer,
        given: Given::Text("libary".to_owned()),
        correct: vec!["library".to_owned()],
        interrupted: false,
        guessed: false,
        has_evidence: true,
        trap: TrapFact::ChosenOptionHasConfidentTrap(true),
        keywords: vec![KeywordCheck {
            word: "tide".to_owned(),
            known: Some(false),
        }],
        blank_answer: None,
        replays: 2,
        after_replay: Some(true),
    }
}

fn cause_of(diagnosis: Diagnosis) -> Option<Cause> {
    match diagnosis {
        Diagnosis::Suggest { cause, .. } => Some(cause),
        _ => None,
    }
}

#[test]
fn f03_r22_order_of_the_steps() {
    // Everything is true at once: the earliest step answers, and each time the earlier
    // evidence is taken away the next step takes over.
    let mut input = base();
    assert_eq!(
        cause_of(diagnose(&input)),
        Some(Cause::Spelling),
        "1 before 2"
    );

    input.given = Given::Choices(vec!["B".to_owned()]);
    input.question_type = QuestionType::ListeningMultipleChoice;
    input.correct = vec!["A".to_owned()];
    assert_eq!(cause_of(diagnose(&input)), Some(Cause::Trap), "2 before 4");

    input.trap = TrapFact::Unknown;
    assert_eq!(
        cause_of(diagnose(&input)),
        Some(Cause::UnknownWord),
        "4 before 6"
    );

    input.keywords[0].known = Some(true);
    input.after_replay = Some(false);
    assert_eq!(cause_of(diagnose(&input)), Some(Cause::NotHeard), "5");

    input.after_replay = Some(true);
    assert_eq!(cause_of(diagnose(&input)), Some(Cause::TooFast), "6");

    input.after_replay = None;
    assert_eq!(diagnose(&input), Diagnosis::NoSuggestion, "7");

    // Step 3 before step 4: a blank "not in time" is not turned into an unknown word.
    let mut blank = base();
    blank.given = Given::Blank;
    blank.trap = TrapFact::Unknown;
    blank.blank_answer = Some(BlankAnswer::NotInTime);
    assert_eq!(
        cause_of(diagnose(&blank)),
        Some(Cause::NotInTime),
        "3 before 4"
    );
    blank.blank_answer = Some(BlankAnswer::DidNotKnow);
    assert_eq!(
        cause_of(diagnose(&blank)),
        Some(Cause::UnknownWord),
        "3 then 4"
    );

    // Step 0 before everything.
    let mut guessed = base();
    guessed.guessed = true;
    assert_eq!(
        diagnose(&guessed),
        Diagnosis::Excluded(ExcludedReason::Guessed)
    );
    let mut interrupted = base();
    interrupted.given = Given::Blank;
    interrupted.interrupted = true;
    assert_eq!(
        diagnose(&interrupted),
        Diagnosis::Excluded(ExcludedReason::InterruptedBlank)
    );
}

#[test]
fn f03_r22_no_evidence_does_not_guess() {
    let mut input = base();
    input.given = Given::Text("bridge".to_owned());
    input.trap = TrapFact::Unknown;
    input.has_evidence = false;
    input.after_replay = Some(true);
    assert_eq!(diagnose(&input), Diagnosis::NoSuggestion);

    input.given = Given::Text("libary".to_owned());
    assert_eq!(
        diagnose(&input),
        Diagnosis::Suggest {
            cause: Cause::Spelling,
            confidence: Confidence::High,
            why: Why::NearMissSpelling,
        },
        "spelling still works without evidence"
    );
}

#[test]
fn f03_r10_guessed_is_excluded() {
    let mut input = base();
    input.guessed = true;
    assert_eq!(
        diagnose(&input),
        Diagnosis::Excluded(ExcludedReason::Guessed)
    );
    input.guessed = false;
    assert_ne!(
        diagnose(&input),
        Diagnosis::Excluded(ExcludedReason::Guessed)
    );
}

#[test]
fn f03_r22_no_rule_ever_suggests_careless_or_other() {
    let all = cases();
    for case in &all {
        if let Diagnosis::Suggest { cause, .. } = diagnose(&case.input()) {
            assert!(
                !matches!(cause, Cause::Careless | Cause::Other | Cause::NeedsCheck),
                "{}",
                case.name
            );
        }
    }
}

#[test]
fn f03_r22_why_keys_are_upper_case_i18n_keys() {
    let all = [
        Why::NearMissSpelling,
        Why::SuffixOnly,
        Why::TrapPassage,
        Why::KeywordUnknown,
        Why::ReplayedStillWrong,
        Why::CorrectAfterReplay,
        Why::BlankNotInTime,
    ];
    let keys: Vec<&str> = all.iter().map(|why| why.as_str()).collect();
    assert_eq!(
        keys,
        [
            "NEAR_MISS_SPELLING",
            "SUFFIX_ONLY",
            "TRAP_PASSAGE",
            "KEYWORD_UNKNOWN",
            "REPLAYED_STILL_WRONG",
            "CORRECT_AFTER_REPLAY",
            "BLANK_NOT_IN_TIME"
        ]
    );
}
