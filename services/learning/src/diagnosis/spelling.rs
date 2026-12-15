//! Step 1 of the rules: is a wrong text answer a near miss of an accepted answer?

use super::{Confidence, Why};

const SHORT_WORD_CHARS: usize = 5;
const SHORT_WORD_DISTANCE: usize = 1;
const LONG_WORD_DISTANCE: usize = 2;
const SUFFIXES: [&str; 3] = ["s", "es", "ed"];

const NUMBER_WORDS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "hundred",
    "thousand",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
    "hundredth",
    "thousandth",
    "zero",
    "million",
    "billion",
];

/// Trimmed, lower case, one space between words.
pub fn normalise(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Edit distance with insert, delete and substitute, on characters.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            let cost = usize::from(ca != cb);
            row[j + 1] = (diagonal + cost).min(above + 1).min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// A number or a number word: a slip there is a hearing problem, not a spelling one.
fn is_numeric(correct: &str) -> bool {
    correct.chars().any(|c| c.is_ascii_digit())
        || correct
            .split_whitespace()
            .any(|token| NUMBER_WORDS.contains(&token))
}

fn is_suffix_pair(a: &str, b: &str) -> bool {
    let plus = |short: &str, long: &str| {
        SUFFIXES
            .iter()
            .any(|suffix| long.strip_prefix(short).is_some_and(|rest| rest == *suffix))
    };
    plus(a, b) || plus(b, a)
}

/// How close one word of the learner is to the matching word of the key.
fn word_match(correct: &str, given: &str) -> Option<(Confidence, Why)> {
    if is_suffix_pair(correct, given) {
        return Some((Confidence::High, Why::SuffixOnly));
    }
    let limit = if correct.chars().count() <= SHORT_WORD_CHARS {
        SHORT_WORD_DISTANCE
    } else {
        LONG_WORD_DISTANCE
    };
    match distance(correct, given) {
        1 => Some((Confidence::High, Why::NearMissSpelling)),
        d if d >= 2 && d <= limit => Some((Confidence::Medium, Why::NearMissSpelling)),
        _ => None,
    }
}

/// One accepted answer against the learner's text (both normalised): the words must be the same
/// in number and exactly one may differ.
fn answer_match(correct: &str, given: &str) -> Option<(Confidence, Why)> {
    if is_numeric(correct) {
        return None;
    }
    let correct_words: Vec<&str> = correct.split(' ').collect();
    let given_words: Vec<&str> = given.split(' ').collect();
    if correct_words.len() != given_words.len() {
        return None;
    }
    let mut differing = correct_words
        .iter()
        .zip(&given_words)
        .filter(|(c, g)| c != g);
    let (c, g) = differing.next()?;
    if differing.next().is_some() {
        return None;
    }
    word_match(c, g)
}

/// The best match over all accepted answers: `High` before `Medium`, the first of equals.
pub fn best_match(accepted: &[String], given: &str) -> Option<(Confidence, Why)> {
    let mut best: Option<(Confidence, Why)> = None;
    for answer in accepted {
        let found = answer_match(&normalise(answer), given);
        best = match (best, found) {
            (None, found) => found,
            (Some(current), Some(candidate))
                if candidate.0 == Confidence::High && current.0 == Confidence::Medium =>
            {
                Some(candidate)
            }
            (kept, _) => kept,
        };
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_counts_insert_delete_substitute() {
        assert_eq!(distance("colour", "color"), 1);
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("same", "same"), 0);
        assert_eq!(distance("ab", "ba"), 2);
    }

    #[test]
    fn normalise_trims_lowers_and_collapses() {
        assert_eq!(normalise("  Fish   AND  Chips "), "fish and chips");
        assert_eq!(normalise(""), "");
    }

    #[test]
    fn numbers_and_number_words_are_not_spelling() {
        assert!(is_numeric("15"));
        assert!(is_numeric("fifteen"));
        assert!(is_numeric("twenty pounds"));
        assert!(is_numeric("3rd"));
        assert!(!is_numeric("forty"));
    }
}
