//! The words a learner highlighted during the exam, for the result (F02-R08).

use std::collections::BTreeSet;

use serde_json::Value;
use uuid::Uuid;

use super::snapshot::Snapshot;

/// The most words the result lists.
pub const MAX_WORDS: usize = 500;

fn is_word_char(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '\'' | '\u{2019}' | '-')
}

/// One word out of a slice of text: spaces and punctuation at both ends are dropped; a slice
/// that still holds a space or any other separator is a phrase, not a word.
fn single_word(slice: &str) -> Option<String> {
    let word = slice.trim_matches(|letter: char| !letter.is_alphanumeric());
    (!word.is_empty() && word.chars().all(is_word_char)).then(|| word.to_owned())
}

/// The single words of the highlights, in question order then start order, repeats dropped
/// ignoring case (the first spelling stays). Offsets count characters of the question text; one
/// outside the text is skipped.
pub fn words(snapshot: &Snapshot, annotations: &[Value]) -> Vec<String> {
    let mut found: Vec<(u32, u64, String)> = Vec::new();
    for item in annotations {
        if item.get("kind").and_then(Value::as_str) != Some("highlight") {
            continue;
        }
        let question = item
            .get("question_id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok())
            .and_then(|id| snapshot.questions.iter().find(|question| question.id == id));
        let start = item.get("start").and_then(Value::as_u64);
        let end = item.get("end").and_then(Value::as_u64);
        let (Some(question), Some(start), Some(end)) = (question, start, end) else {
            continue;
        };
        let (Ok(from), Ok(to)) = (usize::try_from(start), usize::try_from(end)) else {
            continue;
        };
        if from >= to || to > question.prompt.chars().count() {
            continue;
        }
        let slice: String = question.prompt.chars().skip(from).take(to - from).collect();
        if let Some(word) = single_word(&slice) {
            found.push((question.number, start, word));
        }
    }
    found.sort_by_key(|(number, start, _)| (*number, *start));
    let mut seen = BTreeSet::new();
    found
        .into_iter()
        .map(|(_, _, word)| word)
        .filter(|word| seen.insert(word.to_lowercase()))
        .take(MAX_WORDS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f02_r08_single_word_trims_punctuation_and_rejects_phrases() {
        assert_eq!(single_word("curator,").as_deref(), Some("curator"));
        assert_eq!(single_word(" (don't) ").as_deref(), Some("don't"));
        assert_eq!(single_word("well-known").as_deref(), Some("well-known"));
        assert_eq!(single_word("Vi\u{1EC7}t").as_deref(), Some("Vi\u{1EC7}t"));
        assert_eq!(single_word("two words"), None);
        assert_eq!(single_word(", ."), None);
        assert_eq!(single_word("a/b"), None);
    }
}
