//! Vietnamese text: its marks, and the words of a meaning that a learner can search by.

use unicode_normalization::UnicodeNormalization;

use super::MAX_WORD_CHARS;
use crate::vocab::headword_key;

/// The tone and vowel marks of Vietnamese, as they stand after decomposition: grave, acute,
/// circumflex, tilde, breve, hook above, horn and dot below.
const MARKS: [char; 8] = [
    '\u{300}', '\u{301}', '\u{302}', '\u{303}', '\u{306}', '\u{309}', '\u{31b}', '\u{323}',
];
/// The letter `d` with a stroke, which does not decompose.
const STROKED_D: [char; 2] = ['\u{111}', '\u{110}'];
/// A longer piece of a meaning is an explanation, not a word to search by.
const MAX_TERM_WORDS: usize = 5;

/// Whether the text carries a Vietnamese tone or vowel mark.
pub fn has_marks(text: &str) -> bool {
    text.nfd()
        .any(|c| MARKS.contains(&c) || STROKED_D.contains(&c))
}

/// The text as typed on a keyboard without marks.
pub fn plain(text: &str) -> String {
    let bare: String = text
        .nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| if STROKED_D.contains(&c) { 'd' } else { c })
        .collect();
    headword_key(&bare)
}

/// The short pieces of a meaning: bracketed text dropped, split at `, ; .`, at most 5 words.
pub fn terms(meaning: &str) -> Vec<String> {
    let mut depth = 0usize;
    let outside: String = meaning
        .chars()
        .filter(|c| match c {
            '(' | '[' | '{' => {
                depth += 1;
                false
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect();
    outside
        .split([',', ';', '.'])
        .map(headword_key)
        .filter(|term| {
            term.split_whitespace().count() <= MAX_TERM_WORDS
                && term.chars().count() <= MAX_WORD_CHARS
                && term.chars().any(char::is_alphabetic)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f07_r02_marks_are_found_and_removed() {
        // "Dong" with a stroke and a dot below, then "meo" with a grave accent.
        for marked in ["\u{110}\u{1ed9}ng", "m\u{e8}o", "meo\u{300}", "\u{111}i"] {
            assert!(has_marks(marked), "{marked}");
        }
        for unmarked in ["meo", "na\u{ef}ve", ""] {
            assert!(!has_marks(unmarked), "{unmarked}");
        }
        assert_eq!(plain("\u{110}\u{1ed9}ng  V\u{1ead}t"), "dong vat");
        assert_eq!(plain("m\u{1b0}\u{1edd}i"), "muoi");
    }

    #[test]
    fn f07_r02_a_meaning_gives_short_terms() {
        assert_eq!(
            terms(
                "Alpha (beta, gamma); Delta [x] echo. one two three four five, one two three four five six"
            ),
            ["alpha", "delta echo", "one two three four five"]
        );
        assert_eq!(terms("(all in brackets) 12, ..."), Vec::<String>::new());
        // No word is this long.
        assert_eq!(terms(&"a".repeat(101)), Vec::<String>::new());
        // A bracket that is never closed hides the rest, not the start.
        assert_eq!(terms("kept (never closed, hidden"), ["kept"]);
    }
}
