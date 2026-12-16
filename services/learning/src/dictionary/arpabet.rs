//! CMUdict: ARPAbet sounds as IPA (General American).

use super::{Entry, Line, MAX_WORD_CHARS};

const VOWELS: [(&str, &str); 15] = [
    ("AA", "ɑ"),
    ("AE", "æ"),
    ("AH", "ʌ"),
    ("AO", "ɔ"),
    ("AW", "aʊ"),
    ("AY", "aɪ"),
    ("EH", "ɛ"),
    ("ER", "ɝ"),
    ("EY", "eɪ"),
    ("IH", "ɪ"),
    ("IY", "i"),
    ("OW", "oʊ"),
    ("OY", "ɔɪ"),
    ("UH", "ʊ"),
    ("UW", "u"),
];
/// The vowels that sound different without stress.
const UNSTRESSED: [(&str, &str); 2] = [("AH", "ə"), ("ER", "ɚ")];
const CONSONANTS: [(&str, &str); 24] = [
    ("B", "b"),
    ("CH", "tʃ"),
    ("D", "d"),
    ("DH", "ð"),
    ("F", "f"),
    ("G", "ɡ"),
    ("HH", "h"),
    ("JH", "dʒ"),
    ("K", "k"),
    ("L", "l"),
    ("M", "m"),
    ("N", "n"),
    ("NG", "ŋ"),
    ("P", "p"),
    ("R", "ɹ"),
    ("S", "s"),
    ("SH", "ʃ"),
    ("T", "t"),
    ("TH", "θ"),
    ("V", "v"),
    ("W", "w"),
    ("Y", "j"),
    ("Z", "z"),
    ("ZH", "ʒ"),
];
/// Consonant clusters that can start a syllable: a stress mark goes before the whole cluster.
const ONSETS: &str = "P L,P R,P Y,B L,B R,B Y,T R,T W,D R,D W,K L,K R,K W,K Y,G L,G R,G W,\
                      F L,F R,F Y,TH R,SH R,M Y,V Y,HH Y,S P,S T,S K,S M,S N,S L,S W,S P L,\
                      S P R,S T R,S K R,S K W,S K Y";

fn symbol(table: &[(&str, &'static str)], phone: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == phone)
        .map(|(_, ipa)| *ipa)
}

/// Where the syllable of the vowel at `vowel` begins.
fn onset_start(phones: &[&str], vowel: usize) -> usize {
    let mut start = vowel;
    while start > 0 && symbol(&CONSONANTS, phones[start - 1]).is_some() {
        let cluster = phones[start - 1..vowel].join(" ");
        let too_long = vowel - start + 1 > 1 && !ONSETS.split(',').any(|onset| onset == cluster);
        if too_long || cluster == "NG" {
            break;
        }
        start -= 1;
    }
    start
}

/// `None` when a sound is not one of ARPAbet.
fn to_ipa(phones: &[&str]) -> Option<String> {
    let mut symbols = Vec::with_capacity(phones.len());
    let mut marks = vec![""; phones.len()];
    let mut vowels = 0;
    for (index, phone) in phones.iter().enumerate() {
        let stress = phone.chars().last().filter(char::is_ascii_digit);
        let base = stress.map_or(*phone, |_| &phone[..phone.len() - 1]);
        match (symbol(&VOWELS, base), stress) {
            (Some(vowel), Some(stress @ ('0' | '1' | '2'))) => {
                vowels += 1;
                if stress == '0' {
                    symbols.push(symbol(&UNSTRESSED, base).unwrap_or(vowel));
                } else {
                    symbols.push(vowel);
                    marks[onset_start(phones, index)] = if stress == '1' { "ˈ" } else { "ˌ" };
                }
            }
            _ => symbols.push(symbol(&CONSONANTS, phone)?),
        }
    }
    Some(
        symbols
            .iter()
            .zip(marks)
            // A word of one syllable carries no stress mark.
            .flat_map(|(symbol, mark)| [if vowels < 2 { "" } else { mark }, symbol])
            .collect(),
    )
}

/// `word K AE1 T # note` as an entry with its American sound. Comments and blank lines give
/// nothing, and so do the other pronunciations of a word (`word(2)`): the first one is kept.
pub fn parse_line(line: &str) -> Line {
    let mut parts = line
        .split('#')
        .next()
        .unwrap_or_default()
        .split_whitespace();
    let Some(word) = parts.next() else {
        return Line::Ignored;
    };
    if word.starts_with(";;;") || (word.ends_with(')') && word.contains('(')) {
        return Line::Ignored;
    }
    let phones: Vec<&str> = parts.collect();
    let Some(ipa) = to_ipa(&phones).filter(|ipa| !ipa.is_empty()) else {
        return Line::Skipped;
    };
    if word.chars().count() > MAX_WORD_CHARS {
        return Line::Skipped;
    }
    Line::Found {
        entries: vec![Entry {
            ipa_us: Some(ipa),
            // The list has no parts of speech.
            ..Entry::bare(word, "other")
        }],
        links: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::Entry;

    fn sound(line: &str) -> Option<(String, String)> {
        match parse_line(line) {
            Line::Found { entries, .. } => entries
                .into_iter()
                .next()
                .map(|entry| (entry.headword, entry.ipa_us.unwrap_or_default())),
            _ => None,
        }
    }

    #[test]
    fn f07_r02_arpabet_becomes_ipa() {
        for (line, word, ipa) in [
            ("cat K AE1 T", "cat", "k\u{e6}t"),
            ("tomato T AH0 M EY1 T OW2", "tomato", "təˈmeɪˌtoʊ"),
            ("record R IH0 K AO1 R D # verb", "record", "ɹɪˈkɔɹd"),
        ] {
            assert_eq!(sound(line), Some((word.to_owned(), ipa.to_owned())));
        }
    }

    #[test]
    fn f07_r02_cmudict_lines_without_a_first_sound_give_nothing() {
        for line in [";;; a comment", "", "   ", "record(2) R EH1 K ER0 D"] {
            assert_eq!(parse_line(line), Line::Ignored, "{line}");
        }
        for line in ["word", "bad B QQ1 D", "{\"word\": \"cat\"}"] {
            assert_eq!(parse_line(line), Line::Skipped, "{line}");
        }
        let Line::Found { entries, links } = parse_line("cat K AE1 T") else {
            panic!("no entry");
        };
        assert_eq!(
            entries,
            [Entry {
                ipa_us: Some("k\u{e6}t".to_owned()),
                ..Entry::bare("cat", "other")
            }]
        );
        assert!(links.is_empty());
    }
}
