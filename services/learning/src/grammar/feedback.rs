//! The second look at what `ai-media` says about a learner's own sentence. Pure. The output was
//! checked once by `ai-media`; it is checked again here because it is stored and shown. A
//! comment is feedback only: no score, and it never moves mastery. Nothing here logs.

use common::taxonomy::resolve_error_code;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

/// Most issues kept for one sentence.
pub const MAX_ISSUES: usize = 5;
const MAX_QUOTE_CHARS: usize = 500;
const MAX_CORRECTION_CHARS: usize = 500;
const MAX_EXPLANATION_CHARS: usize = 300;

/// The output `grammar_feedback@1`, as far as this service reads it. The issues are looked at one
/// by one so that a badly shaped one is dropped and does not spoil the others.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub needs_check: bool,
    pub issues: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub quote: String,
    pub error_code: String,
    pub correction: String,
    pub explanation_vi: String,
    pub explanation_en: String,
}

/// What is kept and shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub needs_check: bool,
    pub issues: Vec<Issue>,
}

impl Checked {
    /// The stored and shown form: `{needs_check, issues}`.
    pub fn to_json(&self) -> Value {
        json!({
            "needs_check": self.needs_check,
            "issues": self.issues.iter().map(Issue::to_json).collect::<Vec<_>>(),
        })
    }
}

impl Issue {
    pub fn to_json(&self) -> Value {
        json!({
            "quote": self.quote,
            "error_code": self.error_code,
            "correction": self.correction,
            "explanation": {"vi": self.explanation_vi, "en": self.explanation_en},
        })
    }
}

/// NFC and single spaces: the form in which a quote is looked for in the sentence.
fn collapse(text: &str) -> String {
    text.nfc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fits(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn issue_of(entry: &Value, sentence: &str) -> Option<(Issue, bool)> {
    let quote = collapse(text_of(entry, "quote")?);
    let correction = text_of(entry, "correction")?.trim().to_owned();
    let explanation = entry.get("explanation")?;
    let explanation_vi = text_of(explanation, "vi")?.trim().to_owned();
    let explanation_en = text_of(explanation, "en")?.trim().to_owned();
    let label = text_of(entry, "error_code")?;
    if !fits(&quote, MAX_QUOTE_CHARS)
        || !fits(&correction, MAX_CORRECTION_CHARS)
        || !fits(&explanation_vi, MAX_EXPLANATION_CHARS)
        || !fits(&explanation_en, MAX_EXPLANATION_CHARS)
        || !sentence.contains(&quote)
    {
        return None;
    }
    let resolved = resolve_error_code(label);
    Some((
        Issue {
            quote,
            error_code: resolved.value.to_string(),
            correction,
            explanation_vi,
            explanation_en,
        },
        resolved.needs_check,
    ))
}

/// Keeps the issues whose quote is really in the sentence and whose texts have the right size.
/// An issue that is dropped makes `needs_check` true: the comment is incomplete.
pub fn check(sentence: &str, output: &Output) -> Checked {
    let sentence = collapse(sentence);
    let mut needs_check = output.needs_check;
    let mut issues: Vec<Issue> = Vec::new();
    for entry in &output.issues {
        let Some((issue, unsure)) = issue_of(entry, &sentence) else {
            needs_check = true;
            continue;
        };
        needs_check |= unsure;
        let repeated = issues
            .iter()
            .any(|kept| kept.quote == issue.quote && kept.error_code == issue.error_code);
        if repeated {
            continue;
        }
        if issues.len() < MAX_ISSUES {
            issues.push(issue);
        }
    }
    Checked {
        needs_check,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(quote: &str, code: &str) -> Value {
        json!({
            "quote": quote,
            "error_code": code,
            "correction": "I have a cat.",
            "explanation": {"vi": "Can mao tu.", "en": "A noun needs an article."},
        })
    }

    fn output(issues: Vec<Value>) -> Output {
        Output {
            needs_check: false,
            issues,
        }
    }

    #[test]
    fn f08_r07_a_good_issue_is_kept() {
        let checked = check("I have cat.", &output(vec![entry("have cat", "ART-01")]));
        assert!(!checked.needs_check);
        assert_eq!(checked.issues.len(), 1);
        assert_eq!(checked.issues[0].quote, "have cat");
        assert_eq!(checked.issues[0].error_code, "ART-01");
    }

    #[test]
    fn f08_r07_a_quote_that_is_not_in_the_sentence_is_dropped() {
        let checked = check("I have cat.", &output(vec![entry("has dog", "ART-01")]));
        assert!(checked.issues.is_empty());
        assert!(checked.needs_check);
    }

    #[test]
    fn f08_r07_white_space_in_the_quote_is_ignored() {
        let checked = check("I  have\ncat.", &output(vec![entry("have cat", "ART-01")]));
        assert_eq!(checked.issues.len(), 1);
    }

    #[test]
    fn f08_r07_at_most_five_issues_are_kept() {
        let issues: Vec<Value> = ["I", "have", "a", "cat", "now", "here"]
            .iter()
            .map(|word| entry(word, "ART-01"))
            .collect();
        let checked = check("I have a cat now here", &output(issues));
        assert_eq!(checked.issues.len(), 5);
    }

    #[test]
    fn f08_r07_an_unknown_label_becomes_the_fallback_code() {
        let checked = check(
            "I have cat.",
            &output(vec![entry("have cat", "NOT A CODE")]),
        );
        assert_eq!(checked.issues[0].error_code, "OTH-00");
        assert!(checked.needs_check);
    }

    #[test]
    fn f08_r07_texts_that_are_empty_or_too_long_drop_the_issue() {
        let mut long = entry("have cat", "ART-01");
        long["correction"] = json!("x".repeat(600));
        let mut empty = entry("have cat", "ART-01");
        empty["explanation"]["en"] = json!("  ");
        let mut control = entry("have cat", "ART-01");
        control["correction"] = json!("a\u{0007}b");
        let mut wordy = entry("have cat", "ART-01");
        wordy["explanation"]["vi"] = json!("x".repeat(301));
        for bad in [long, empty, control, wordy, json!("text"), json!({})] {
            let checked = check("I have cat.", &output(vec![bad]));
            assert!(checked.issues.is_empty());
            assert!(checked.needs_check);
        }
    }

    #[test]
    fn f08_r07_no_issue_is_a_valid_comment() {
        let checked = check("I have a cat.", &output(Vec::new()));
        assert!(checked.issues.is_empty());
        assert!(!checked.needs_check);
        assert_eq!(
            checked.to_json(),
            json!({"needs_check": false, "issues": []})
        );
    }

    #[test]
    fn f08_r07_a_repeated_issue_is_kept_once() {
        let two = vec![entry("have cat", "ART-01"), entry("have cat", "ART-01")];
        assert_eq!(check("I have cat.", &output(two)).issues.len(), 1);
    }

    #[test]
    fn f08_r07_the_flag_of_the_model_is_kept() {
        let mut out = output(vec![entry("have cat", "ART-01")]);
        out.needs_check = true;
        assert!(check("I have cat.", &out).needs_check);
    }
}
