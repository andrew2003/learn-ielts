//! Why a wrong answer is wrong. The reason never changes right or wrong; it only tells the
//! learner what to look at.

use serde::Serialize;

use super::limit;
use crate::domain::snapshot::WordLimit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Reason {
    Spelling,
    WordLimit,
    Wrong,
    Empty,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Spelling => "SPELLING",
            Reason::WordLimit => "WORD_LIMIT",
            Reason::Wrong => "WRONG",
            Reason::Empty => "EMPTY",
        }
    }
}

/// Edit distance of two texts, counted in characters, or `None` when it is more than `max`.
fn distance_within(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, left) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, right) in b.iter().enumerate() {
            let substitute = previous[j] + usize::from(left != right);
            let delete = previous[j + 1] + 1;
            let insert = current[j] + 1;
            current.push(substitute.min(delete).min(insert));
        }
        previous = current;
    }
    previous.last().copied().filter(|found| *found <= max)
}

/// One slip from a key of 4 to 7 letters, two from a key of 8 or more.
fn is_near(given: &str, key: &str) -> bool {
    let max = match key.chars().count() {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    distance_within(given, key, max).is_some()
}

/// The reason for a non-empty answer that matches no key. `given` is the answer as written (for
/// the word limit), `normalized` is its comparable form, `keys` are comparable keys.
pub fn classify(
    given: &str,
    normalized: &str,
    limit: Option<WordLimit>,
    keys: &[String],
) -> Reason {
    if limit.is_some_and(|limit| limit::is_over(given, limit))
        && !keys.iter().any(|key| key == normalized)
    {
        return Reason::WordLimit;
    }
    if keys
        .iter()
        .any(|key| key != normalized && is_near(normalized, key))
    {
        return Reason::Spelling;
    }
    Reason::Wrong
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_is_counted_in_characters_up_to_a_bound() {
        assert_eq!(distance_within("library", "libary", 1), Some(1));
        assert_eq!(distance_within("library", "lbray", 1), None);
        assert_eq!(distance_within("library", "lbray", 2), Some(2));
        assert_eq!(distance_within("same", "same", 0), Some(0));
        assert_eq!(distance_within("a", "abcd", 2), None);
    }

    #[test]
    fn near_depends_on_the_length_of_the_key() {
        assert!(!is_near("cat", "cut"));
        assert!(is_near("tabl", "table"));
        assert!(is_near("bookk", "book"));
        assert!(is_near("bokk", "book"));
        assert!(is_near("libray", "library"));
        assert!(!is_near("libry", "librarian"));
        assert!(is_near("accomodation", "accommodation"));
        assert!(!is_near("acomodaton", "accommodation"));
    }
}
