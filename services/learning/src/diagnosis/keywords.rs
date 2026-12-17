//! The words of an evidence sentence the learner is asked about (F03-R10, F03-R18): at most
//! three, in lower case and letters only, five letters or more, not a common word and not a word
//! of an accepted answer. Words the learner has no card for come first, then the longest (ties:
//! the first seen); the chosen three are returned in the order of the sentence. Pure.

use std::cmp::Reverse;
use std::collections::HashSet;

use super::MAX_KEYWORDS;

const MIN_LETTERS: usize = 5;

const STOP_WORDS: &[&str] = &[
    "about",
    "above",
    "after",
    "again",
    "against",
    "almost",
    "along",
    "already",
    "also",
    "although",
    "always",
    "among",
    "another",
    "anyone",
    "anything",
    "around",
    "because",
    "become",
    "been",
    "before",
    "behind",
    "being",
    "below",
    "between",
    "both",
    "cannot",
    "could",
    "doing",
    "during",
    "each",
    "either",
    "enough",
    "even",
    "every",
    "everyone",
    "everything",
    "first",
    "found",
    "from",
    "further",
    "going",
    "great",
    "having",
    "hence",
    "here",
    "however",
    "indeed",
    "inside",
    "instead",
    "into",
    "itself",
    "just",
    "know",
    "later",
    "least",
    "less",
    "little",
    "maybe",
    "might",
    "more",
    "most",
    "much",
    "must",
    "myself",
    "never",
    "next",
    "nobody",
    "nothing",
    "often",
    "once",
    "only",
    "other",
    "others",
    "ought",
    "ourselves",
    "outside",
    "over",
    "perhaps",
    "quite",
    "rather",
    "really",
    "right",
    "same",
    "shall",
    "should",
    "since",
    "some",
    "somebody",
    "someone",
    "something",
    "sometimes",
    "still",
    "such",
    "than",
    "that",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "therefore",
    "these",
    "they",
    "thing",
    "things",
    "think",
    "this",
    "those",
    "though",
    "through",
    "thus",
    "together",
    "under",
    "until",
    "upon",
    "very",
    "want",
    "were",
    "what",
    "whatever",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "whom",
    "whose",
    "will",
    "with",
    "within",
    "without",
    "would",
    "yourself",
    "yours",
];

fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Every word of `sentence` the learner may be asked about, in the order of the sentence,
/// leaving out the words of `accepted` answers.
pub fn candidates(sentence: &str, accepted: &[String]) -> Vec<String> {
    let answer_words: Vec<String> = accepted.iter().flat_map(|text| words_of(text)).collect();
    let mut found: Vec<String> = Vec::new();
    for word in words_of(sentence) {
        if word.chars().count() >= MIN_LETTERS
            && !STOP_WORDS.contains(&word.as_str())
            && !answer_words.contains(&word)
            && !found.contains(&word)
        {
            found.push(word);
        }
    }
    found
}

/// The words to ask about. `held` is the word keys of the learner's cards.
pub fn keywords(sentence: &str, accepted: &[String], held: &HashSet<String>) -> Vec<String> {
    let mut ranked: Vec<(usize, String)> = candidates(sentence, accepted)
        .into_iter()
        .enumerate()
        .collect();
    ranked
        .sort_by_key(|(place, word)| (held.contains(word), Reverse(word.chars().count()), *place));
    ranked.truncate(MAX_KEYWORDS);
    ranked.sort_by_key(|(place, _)| *place);
    ranked.into_iter().map(|(_, word)| word).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f03_r18_keywords_skip_the_answer_and_common_words_and_keep_sentence_order() {
        let keywords = |sentence: &str, accepted: &[String]| {
            super::keywords(sentence, accepted, &HashSet::new())
        };
        let accepted = vec!["nine".to_owned()];
        let found = keywords("The library opens at nine on weekdays", &accepted);
        assert_eq!(found, ["library", "opens", "weekdays"]);
        let found = keywords("Registration closes at nine o'clock on Friday evening", &[]);
        assert_eq!(found, ["registration", "closes", "evening"]);
        assert!(keywords("It is on the way", &[]).is_empty());
        assert_eq!(keywords("Library library LIBRARY", &[]), ["library"]);
        let answer = vec!["Library".to_owned()];
        assert!(keywords("the library", &answer).is_empty());
    }
}
