//! What a lookup answers: the sources merged into one entry per word and part of speech, the
//! words suggested when nothing is found, and the credit each licence asks for (F07-R17).

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use uuid::Uuid;

use super::{Entry, Source};

/// At most this many entries in one answer.
pub const MAX_ENTRIES: usize = 20;
/// At most this many suggested words.
pub const MAX_SUGGESTIONS: usize = 10;
/// Of them, at most this many are other spellings.
const MAX_SPELLINGS: usize = 5;
/// The most letters added, removed, changed or swapped for a word to count as the one meant.
const MAX_DISTANCE: usize = 2;
const MAX_FAMILY_WORDS: usize = 20;
const CAMBRIDGE: &str = "https://dictionary.cambridge.org/dictionary/english/";

/// One stored entry with the source it came from.
#[derive(Debug, Clone)]
pub struct StoredEntry {
    pub source: Source,
    pub headword_key: String,
    pub entry: Entry,
}

#[derive(Debug, Clone, Serialize)]
pub struct Meaning {
    pub vi: Option<String>,
    pub en: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoundSense {
    pub sense_id: Uuid,
    pub meaning: Meaning,
    pub examples: Vec<String>,
    pub cefr: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoundEntry {
    pub headword: String,
    pub pos: &'static str,
    pub ipa_uk: Option<String>,
    pub ipa_us: Option<String>,
    pub senses: Vec<FoundSense>,
    pub word_family: Vec<String>,
    /// A link for the learner to open: nothing is ever fetched from it (F07-R16).
    pub cambridge_url: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Credit {
    pub source: &'static str,
    pub licence: &'static str,
    pub url: &'static str,
}

/// The `DictionaryLookup` of the contract.
#[derive(Debug, Clone, Serialize)]
pub struct Lookup {
    pub query: String,
    pub entries: Vec<FoundEntry>,
    pub suggestions: Vec<String>,
    pub attribution: Vec<Credit>,
}

pub fn credit(source: Source) -> Credit {
    let (source, licence, url) = match source {
        Source::EnWiktionary => (
            "English Wiktionary (kaikki.org)",
            "CC BY-SA 4.0",
            "https://en.wiktionary.org/wiki/Wiktionary:Copyrights",
        ),
        Source::ViWiktionary => (
            "Vietnamese Wiktionary (kaikki.org)",
            "CC BY-SA 4.0",
            "https://creativecommons.org/licenses/by-sa/4.0/",
        ),
        Source::CmuDict => (
            "CMU Pronouncing Dictionary",
            "BSD-2-Clause",
            "https://github.com/cmusphinx/cmudict/blob/master/LICENSE",
        ),
        Source::CefrJ => (
            "CEFR-J Wordlist 1.5, Tono Laboratory (TUFS)",
            "Free with citation",
            "https://github.com/openlanguageprofiles/olp-en-cefrj",
        ),
        Source::Octanove => (
            "Octanove Vocabulary Profile C1/C2",
            "CC BY-SA 4.0",
            "https://github.com/openlanguageprofiles/olp-en-cefrj",
        ),
    };
    Credit {
        source,
        licence,
        url,
    }
}

pub fn cambridge_url(headword: &str) -> String {
    let mut url = CAMBRIDGE.to_owned();
    for byte in headword.to_lowercase().bytes() {
        match byte {
            b' ' => url.push('-'),
            b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => url.push(char::from(byte)),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

/// An entry of an answer with the sources that something in it came from.
pub struct Merged {
    pub entry: FoundEntry,
    pub sources: BTreeSet<Source>,
}

/// One entry per headword and part of speech out of the rows of the sources, in the order of
/// the English edition. `rows` may hold a word and then the spelling it stands for; `spelling`
/// is then the headword all of them are shown under. A group without a meaning is left out.
pub fn merge(rows: &[&StoredEntry], spelling: Option<&str>) -> Vec<Merged> {
    let headword = |row: &StoredEntry| spelling.unwrap_or(&row.entry.headword).to_owned();
    // The level of a part of speech, whichever word list gives the easiest one.
    let mut levels: HashMap<&str, (&'static str, Source)> = HashMap::new();
    for row in rows {
        if let Some(level) = row.entry.cefr {
            let known = levels.entry(row.entry.pos).or_insert((level, row.source));
            if level < known.0 {
                *known = (level, row.source);
            }
        }
    }

    let mut groups: Vec<(String, &'static str)> = Vec::new();
    for source in [Source::EnWiktionary, Source::ViWiktionary] {
        for row in rows.iter().filter(|row| row.source == source) {
            let group = (headword(row), row.entry.pos);
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
    }

    groups
        .into_iter()
        .filter_map(|(word, pos)| {
            let of = |source: Source| {
                let word = &word;
                rows.iter().copied().filter(move |row| {
                    row.source == source && row.entry.pos == pos && headword(row) == *word
                })
            };
            let mut sources = BTreeSet::new();
            let level = levels.get(pos).copied();

            let mut senses: Vec<FoundSense> = Vec::new();
            for row in of(Source::ViWiktionary).chain(of(Source::EnWiktionary)) {
                for sense in &row.entry.senses {
                    if senses.iter().any(|known| known.sense_id == sense.id) {
                        continue;
                    }
                    sources.insert(row.source);
                    senses.push(FoundSense {
                        sense_id: sense.id,
                        meaning: Meaning {
                            vi: sense.meaning_vi.clone(),
                            en: sense.meaning_en.clone(),
                        },
                        examples: sense.examples.clone(),
                        cefr: level.map(|(level, _)| level),
                    });
                }
            }
            if senses.is_empty() {
                return None;
            }
            sources.extend(level.map(|(_, source)| source));

            let wiktionaries = || of(Source::EnWiktionary).chain(of(Source::ViWiktionary));
            let ipa_uk = wiktionaries().find_map(|row| {
                let ipa = row.entry.ipa_uk.clone()?;
                Some((ipa, row.source))
            });
            // CMUdict has no parts of speech: its sound is of the word.
            let cmudict = rows
                .iter()
                .copied()
                .filter(|row| row.source == Source::CmuDict);
            let ipa_us = wiktionaries().chain(cmudict).find_map(|row| {
                let ipa = row.entry.ipa_us.clone()?;
                Some((ipa, row.source))
            });
            let mut word_family: Vec<String> = Vec::new();
            for row in wiktionaries() {
                for relative in &row.entry.word_family {
                    if word_family.len() < MAX_FAMILY_WORDS && !word_family.contains(relative) {
                        sources.insert(row.source);
                        word_family.push(relative.clone());
                    }
                }
            }
            sources.extend(ipa_uk.iter().chain(&ipa_us).map(|(_, source)| *source));

            Some(Merged {
                entry: FoundEntry {
                    cambridge_url: cambridge_url(&word),
                    headword: word,
                    pos,
                    ipa_uk: ipa_uk.map(|(ipa, _)| ipa),
                    ipa_us: ipa_us.map(|(ipa, _)| ipa),
                    senses,
                    word_family,
                },
                sources,
            })
        })
        .collect()
}

/// A word that can be suggested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub key: String,
    pub word: String,
    /// How many meanings it has: the commoner word of two has more.
    pub senses: i64,
    pub sources: Vec<Source>,
}

/// Damerau-Levenshtein distance (adjacent swaps), `None` when it is over `MAX_DISTANCE`.
pub(crate) fn distance(a: &[char], b: &[char]) -> Option<usize> {
    if a.len().abs_diff(b.len()) > MAX_DISTANCE {
        return None;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let substituted = previous[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut cost = substituted.min(current[j - 1] + 1).min(previous[j] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cost = cost.min(before[j - 2] + 1);
            }
            current[j] = cost;
        }
        if current.iter().all(|cost| *cost > MAX_DISTANCE) {
            return None;
        }
        before = std::mem::replace(&mut previous, current);
    }
    previous
        .last()
        .copied()
        .filter(|distance| *distance <= MAX_DISTANCE)
}

/// The words closest to a word that was not found: nearest first, then the ones with more
/// meanings, then the alphabet. The word itself is not a suggestion.
pub fn nearest(query: &str, candidates: &[Candidate]) -> Vec<Candidate> {
    let wanted: Vec<char> = query.chars().collect();
    let mut close: Vec<(usize, &Candidate)> = candidates
        .iter()
        .filter(|candidate| candidate.key != query)
        .filter_map(|candidate| {
            let key: Vec<char> = candidate.key.chars().collect();
            distance(&wanted, &key).map(|distance| (distance, candidate))
        })
        .collect();
    close.sort_by(|(a_distance, a), (b_distance, b)| {
        a_distance
            .cmp(b_distance)
            .then(b.senses.cmp(&a.senses))
            .then_with(|| a.key.cmp(&b.key))
    });
    close
        .into_iter()
        .take(MAX_SPELLINGS)
        .map(|(_, candidate)| candidate.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(a: &str, b: &str) -> Option<usize> {
        let chars = |text: &str| text.chars().collect::<Vec<_>>();
        distance(&chars(a), &chars(b))
    }

    #[test]
    fn f07_r02_distance_counts_edits_and_swaps_up_to_two() {
        for (a, b, expected) in [
            ("cat", "cat", Some(0)),
            ("cta", "cat", Some(1)),
            ("recieve", "receive", Some(1)),
            ("curatr", "curator", Some(1)),
            ("kitten", "sitten", Some(1)),
            ("abcd", "badc", Some(2)),
            ("ab", "abcd", Some(2)),
            ("kitten", "sitting", None),
            ("a", "abcd", None),
            ("", "ab", Some(2)),
        ] {
            assert_eq!(measured(a, b), expected, "{a} {b}");
            assert_eq!(measured(b, a), expected, "{b} {a}");
        }
    }

    #[test]
    fn f07_r02_spellings_are_ranked_by_distance_meanings_and_alphabet() {
        let word = |key: &str, senses: i64| Candidate {
            key: key.to_owned(),
            word: key.to_owned(),
            senses,
            sources: Vec::new(),
        };
        let candidates = [
            word("cart", 1),
            word("cat", 1),
            word("car", 9),
            word("cast", 5),
            word("coat", 5),
            word("chart", 9),
            word("dog", 9),
            word("can", 2),
        ];
        let found: Vec<String> = nearest("cat", &candidates)
            .into_iter()
            .map(|candidate| candidate.word)
            .collect();
        assert_eq!(found, ["car", "cast", "coat", "can", "cart"]);
    }

    #[test]
    fn f07_r16_the_cambridge_link_is_built_from_the_headword() {
        for (word, end) in [
            ("Car park", "car-park"),
            ("o'clock", "o%27clock"),
            ("a/b?c#d", "a%2Fb%3Fc%23d"),
            ("caf\u{e9}", "caf%C3%A9"),
        ] {
            assert_eq!(cambridge_url(word), format!("{CAMBRIDGE}{end}"));
        }
    }
}
