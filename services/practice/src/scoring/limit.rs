//! The word limit of a question ("NO MORE THAN TWO WORDS AND/OR A NUMBER").

use crate::domain::snapshot::WordLimit;

/// A token made only of digits and `, . : / £ $ € % -`, with at least one digit.
fn is_number(token: &str) -> bool {
    token.chars().any(|c| c.is_ascii_digit())
        && token.chars().all(|c| {
            c.is_ascii_digit() || matches!(c, ',' | '.' | ':' | '/' | '£' | '$' | '€' | '%' | '-')
        })
}

/// `(words, numbers)` of an answer as the learner wrote it. A hyphenated word is one word.
pub fn counts(text: &str) -> (i64, i64) {
    let mut words = 0;
    let mut numbers = 0;
    for token in text.split_whitespace() {
        if is_number(token) {
            numbers += 1;
        } else {
            words += 1;
        }
    }
    (words, numbers)
}

pub fn is_over(text: &str, limit: WordLimit) -> bool {
    let (words, numbers) = counts(text);
    words > limit.words || numbers > limit.numbers
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_AND_ONE: WordLimit = WordLimit {
        words: 2,
        numbers: 1,
    };

    #[test]
    fn numbers_and_words_are_told_apart() {
        assert_eq!(counts("the library"), (2, 0));
        assert_eq!(counts("12 June"), (1, 1));
        assert_eq!(counts("£1,200.50"), (0, 1));
        assert_eq!(counts("10:30 am"), (1, 1));
        assert_eq!(counts("ice-cream"), (1, 0));
        assert_eq!(counts("-"), (1, 0));
        assert_eq!(counts("2-3 4% 5/6"), (0, 3));
        assert_eq!(counts("  "), (0, 0));
    }

    #[test]
    fn the_limit_counts_words_and_numbers_separately() {
        assert!(!is_over("big library", TWO_AND_ONE));
        assert!(is_over("the big library", TWO_AND_ONE));
        assert!(!is_over("big library 5", TWO_AND_ONE));
        assert!(is_over("5 6", TWO_AND_ONE));
    }
}
