//! Whether a phrase is one of a reference list's: as one of its expressions, word for word, or as
//! a headword and its partner in either order. English endings are allowed and determiners are
//! dropped. Pure. Phrases may be a person's own text: never logged.

use std::collections::BTreeSet;

use common::phrase::{has_matchable_word, phrase_in_sentence, words};

/// Phrases are 2 to 6 words.
pub const WORDS: std::ops::RangeInclusive<usize> = 2..=6;

/// Words too common to look a phrase up by, when it has another one.
const LOOKUP_SKIPPED: [&str; 17] = [
    "of", "in", "on", "to", "at", "for", "with", "by", "from", "up", "out", "off", "into", "be",
    "do", "and", "as",
];

/// One entry of the reference list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListKey {
    pub words: Vec<String>,
    /// A headword and partner: the two words may come either way round.
    pub any_order: bool,
}

/// The words of a phrase as the list keeps them.
pub fn key_words(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|word| has_matchable_word(word))
        .collect()
}

/// The word without each ending it may have. Extra forms that are no word do no harm: what is
/// found with them is checked by [`is_listed`].
fn stems(word: &str) -> Vec<String> {
    let mut found = vec![word.to_owned()];
    for ending in ["s", "es", "ed", "ing", "d", "r", "st", "er", "est"] {
        let Some(stem) = word.strip_suffix(ending).filter(|stem| !stem.is_empty()) else {
            continue;
        };
        found.push(stem.to_owned());
        found.push(format!("{stem}e"));
        let mut letters = stem.chars().rev();
        if let (Some(last), Some(before)) = (letters.next(), letters.next())
            && last == before
        {
            found.push(stem[..stem.len() - last.len_utf8()].to_owned());
        }
    }
    for ending in ["ies", "ied"] {
        if let Some(stem) = word.strip_suffix(ending) {
            found.push(format!("{stem}y"));
        }
    }
    found
}

/// The words to fetch the entries of the list by: any entry that may match one of the phrases
/// holds one of them. A phrase whose every word is irregularly inflected is not found.
pub fn lookup_words<'a>(phrases: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found = BTreeSet::new();
    for phrase in phrases {
        let wanted = key_words(phrase);
        let telling: Vec<&String> = wanted
            .iter()
            .filter(|word| !LOOKUP_SKIPPED.contains(&word.as_str()))
            .collect();
        let chosen = if telling.is_empty() {
            wanted.iter().collect()
        } else {
            telling
        };
        found.extend(chosen.into_iter().flat_map(|word| stems(word)));
    }
    found.into_iter().collect()
}

fn same(listed: &str, word: &str) -> bool {
    listed == word || phrase_in_sentence(listed, word)
}

fn matches(listed: &[String], wanted: &[String]) -> bool {
    listed.len() == wanted.len()
        && listed
            .iter()
            .zip(wanted)
            .all(|(listed, word)| same(listed, word))
}

pub fn is_listed(phrase: &str, list: &[ListKey]) -> bool {
    let wanted = key_words(phrase);
    if !WORDS.contains(&wanted.len()) {
        return false;
    }
    let turned: Vec<String> = wanted.iter().rev().cloned().collect();
    list.iter().any(|key| {
        matches(&key.words, &wanted)
            || (key.any_order && wanted.len() == 2 && matches(&key.words, &turned))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str, any_order: bool) -> ListKey {
        ListKey {
            words: key_words(text),
            any_order,
        }
    }

    #[test]
    fn f07_r22_a_phrase_is_listed_by_its_base_forms() {
        let list = [
            key("make progress", true),
            key("make decision", true),
            key("take into account", false),
            key("stop smoking", false),
        ];
        for phrase in [
            "make progress",
            "makes progress",
            "made a decision",
            "making progress",
            "progress made",
            "took into account",
            "stopped smoking",
        ] {
            assert!(is_listed(phrase, &list), "{phrase}");
            let looked_up = lookup_words([phrase]);
            assert!(
                list.iter()
                    .filter(|key| is_listed(phrase, std::slice::from_ref(*key)))
                    .all(|key| key.words.iter().any(|word| looked_up.contains(word))),
                "{phrase} is not found by {looked_up:?}"
            );
        }
        for phrase in [
            "make",
            "account into take",
            "make good progress",
            "do progress",
            "the progress",
        ] {
            assert!(!is_listed(phrase, &list), "{phrase}");
        }
    }

    #[test]
    fn f07_r22_determiners_are_not_words_of_a_key() {
        assert_eq!(
            key_words("Make THE most of it"),
            ["make", "most", "of", "it"]
        );
    }
}
