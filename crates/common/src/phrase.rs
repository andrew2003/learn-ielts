//! Whether the words of a phrase are in a sentence, allowing English endings, and where they are.
//! Pure. Phrases and sentences are people's own text: never logged.

use std::collections::BTreeSet;
use std::ops::Range;

const DETERMINERS: [&str; 10] = [
    "a", "an", "the", "my", "your", "his", "her", "its", "our", "their",
];
const IRREGULAR: [&str; 47] = [
    "be am is are was were been being",
    "become became becoming",
    "break broke broken",
    "bring brought",
    "build built",
    "buy bought",
    "catch caught",
    "choose chose chosen choosing",
    "come came coming",
    "do does did done doing",
    "draw drew drawn",
    "drive drove driven driving",
    "fall fell fallen",
    "feel felt",
    "find found",
    "get got gotten getting",
    "give gave given giving",
    "go goes went gone",
    "grow grew grown",
    "have has had having",
    "hold held",
    "keep kept",
    "know knew known",
    "lead led",
    "leave left leaving",
    "lose lost losing",
    "make made making",
    "meet met",
    "pay paid",
    "put putting",
    "rise rose risen rising",
    "run ran running",
    "say said",
    "see saw seen",
    "sell sold",
    "send sent",
    "set setting",
    "sit sat sitting",
    "spend spent",
    "stand stood",
    "take took taken taking",
    "teach taught",
    "tell told",
    "think thought",
    "wear wore worn",
    "win won winning",
    "write wrote written writing",
];

/// A word of a text and the bytes of that text it stands on.
struct Token {
    text: String,
    range: Range<usize>,
}

/// Lower-case English words and numbers, each with at most one ending after an apostrophe.
fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<(char, usize, usize)> = text
        .char_indices()
        .flat_map(|(at, original)| {
            let end = at + original.len_utf8();
            original.to_lowercase().map(move |lower| {
                let lower = if lower == '\u{2019}' { '\'' } else { lower };
                (lower, at, end)
            })
        })
        .collect();
    let in_word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let is = |at: usize, check: &dyn Fn(char) -> bool| chars.get(at).is_some_and(|c| check(c.0));
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if !is(at, &in_word) {
            at += 1;
            continue;
        }
        let start = at;
        while is(at, &in_word) {
            at += 1;
        }
        if is(at, &|c| c == '\'') && is(at + 1, &|c| c.is_ascii_lowercase()) {
            at += 1;
            while is(at, &|c| c.is_ascii_lowercase()) {
                at += 1;
            }
        }
        found.push(Token {
            text: chars[start..at].iter().map(|c| c.0).collect(),
            range: chars[start].1..chars[at - 1].2,
        });
    }
    found
}

/// The words of a text as they are compared.
pub fn words(text: &str) -> Vec<String> {
    tokens(text).into_iter().map(|token| token.text).collect()
}

/// The word with its regular and irregular endings. `word` comes from [`words`], so it is ASCII.
fn forms(word: &str) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = ["", "s", "es", "ed", "ing", "d", "r", "st", "er", "est"]
        .iter()
        .map(|ending| format!("{word}{ending}"))
        .collect();
    if let Some(stem) = word.strip_suffix('e') {
        found.insert(format!("{stem}ing"));
    }
    if let Some(stem) = word.strip_suffix('y') {
        found.insert(format!("{stem}ies"));
        found.insert(format!("{stem}ied"));
    }
    let letters: Vec<char> = word.chars().collect();
    let vowel = |c: char| "aeiou".contains(c);
    if let [.., before, last] = letters[..]
        && letters.len() > 2
        && !(vowel(last) || "wxy".contains(last))
        && vowel(before)
    {
        found.insert(format!("{word}{last}ed"));
        found.insert(format!("{word}{last}ing"));
    }
    for group in IRREGULAR {
        if group.split(' ').any(|form| form == word) {
            found.extend(group.split(' ').map(str::to_owned));
        }
    }
    found
}

fn same_word(a: &str, b: &str) -> bool {
    forms(b).contains(a) || forms(a).contains(b)
}

/// The words of the phrase that a sentence must hold: determiners aside.
fn wanted(phrase: &str) -> Vec<String> {
    words(phrase)
        .into_iter()
        .filter(|word| !DETERMINERS.contains(&word.as_str()))
        .collect()
}

/// Whether the phrase has a word that can be looked for.
pub fn has_matchable_word(phrase: &str) -> bool {
    !wanted(phrase).is_empty()
}

/// Every word of the phrase, determiners aside, is in the sentence, allowing endings. A word of the
/// sentence serves only once.
pub fn phrase_in_sentence(phrase: &str, sentence: &str) -> bool {
    let wanted = wanted(phrase);
    let mut free = words(sentence);
    for word in &wanted {
        match free.iter().position(|token| same_word(word, token)) {
            Some(index) => {
                free.remove(index);
            }
            None => return false,
        }
    }
    !wanted.is_empty()
}

/// The places in `tokens` of the closest words that make up the phrase, among the free ones.
fn closest(wanted: &[String], tokens: &[Token], free: &[bool]) -> Option<Vec<usize>> {
    let mut best: Option<Vec<usize>> = None;
    for start in 0..tokens.len() {
        let mut missing: Vec<&String> = wanted.iter().collect();
        let mut picked = Vec::new();
        for at in start..tokens.len() {
            let found = free[at]
                .then(|| {
                    missing
                        .iter()
                        .position(|word| same_word(word, &tokens[at].text))
                })
                .flatten();
            if let Some(index) = found {
                missing.remove(index);
                picked.push(at);
            } else if at == start {
                break;
            }
            if missing.is_empty() {
                break;
            }
        }
        let span = |places: &[usize]| places.last().zip(places.first()).map(|(l, f)| l - f);
        if missing.is_empty() && best.as_ref().is_none_or(|best| span(&picked) < span(best)) {
            best = Some(picked);
        }
    }
    best
}

/// The range widened to the whole word of the original text: a letter outside English is not
/// part of a token.
fn whole_word(text: &str, range: Range<usize>) -> Range<usize> {
    let part = |c: &char| c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(c);
    let before: usize = text[..range.start]
        .chars()
        .rev()
        .take_while(part)
        .map(char::len_utf8)
        .sum();
    let after: usize = text[range.end..]
        .chars()
        .take_while(part)
        .map(char::len_utf8)
        .sum();
    range.start - before..range.end + after
}

/// The bytes of `sentence` that hold the words of the phrase, every time it is there, in order.
/// `None` when the phrase is not in the sentence.
pub fn ranges_in_sentence(phrase: &str, sentence: &str) -> Option<Vec<Range<usize>>> {
    let wanted = wanted(phrase);
    if wanted.is_empty() {
        return None;
    }
    let tokens = tokens(sentence);
    let mut free = vec![true; tokens.len()];
    let mut places = Vec::new();
    while let Some(found) = closest(&wanted, &tokens, &free) {
        for at in found {
            free[at] = false;
            places.push(at);
        }
    }
    places.sort_unstable();
    let mut ranges: Vec<Range<usize>> = Vec::with_capacity(places.len());
    for at in places {
        let range = whole_word(sentence, tokens[at].range.clone());
        match ranges.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => ranges.push(range),
        }
    }
    (!ranges.is_empty()).then_some(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blanked(phrase: &str, sentence: &str) -> Option<String> {
        let ranges = ranges_in_sentence(phrase, sentence)?;
        let mut text = sentence.to_owned();
        for range in ranges.iter().rev() {
            text.replace_range(range.clone(), "____");
        }
        Some(text)
    }

    #[test]
    fn f07_r28_words_and_endings_are_matched() {
        for (phrase, sentence) in [
            ("take a decision", "She took the decision."),
            ("make progress", "They are making good progress."),
            ("stop smoking", "He stopped smoking."),
            ("carry a bag", "She carried two bags."),
            ("children's book", "A children\u{2019}s book."),
        ] {
            assert!(phrase_in_sentence(phrase, sentence), "{phrase}");
        }
        assert!(!phrase_in_sentence("the a", "The a."));
        assert!(!phrase_in_sentence("very very", "It is very good."));
        assert!(!phrase_in_sentence("heavy rain", "Heavy traffic."));
        assert_eq!(words("'quoted' don't"), ["quoted", "don't"]);
    }

    #[test]
    fn f07_r24_the_matched_words_are_found_where_they_are() {
        for (phrase, sentence, expected) in [
            (
                "make progress",
                "We made good progress.",
                "We ____ good ____.",
            ),
            (
                "take a decision",
                "She took the decision.",
                "She ____ the ____.",
            ),
            (
                "children's book",
                "Café: a CHILDREN\u{2019}S Book \u{2014} hay.",
                "Café: a ____ ____ \u{2014} hay.",
            ),
            (
                "visit a café",
                "We visit a café today.",
                "We ____ a ____ today.",
            ),
            // The closest words are the phrase, not an earlier lone one.
            (
                "make progress",
                "I made a cake and then we made progress.",
                "I made a cake and then we ____ ____.",
            ),
            // A phrase said twice would give itself away.
            (
                "make progress",
                "Make progress, keep making progress.",
                "____ ____, keep ____ ____.",
            ),
            ("make progress", "Progress was made.", "____ was ____."),
        ] {
            assert_eq!(
                blanked(phrase, sentence).as_deref(),
                Some(expected),
                "{sentence}"
            );
        }
        assert_eq!(ranges_in_sentence("heavy rain", "Heavy traffic."), None);
        assert_eq!(ranges_in_sentence("the a", "The a."), None);
    }

    #[test]
    fn f07_r20_a_phrase_needs_a_word_that_can_be_found() {
        assert!(has_matchable_word("make progress"));
        assert!(has_matchable_word("in the end"));
        assert!(!has_matchable_word("the a"));
        assert!(!has_matchable_word("\u{2014} !"));
    }
}
