//! Finding a word in transcript sentences (F07-R05): what counts as the word, where in an audio
//! file a sentence is heard, and which of the matches are given. Pure: no database, no clock.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::playback::plan;
use super::transcript::{SentenceOut, build};
use super::tree::{AudioFile, SectionContent, TranscriptSource};

pub const MAX_WORD_CHARS: usize = 60;
pub const MAX_TOKENS: usize = 5;

/// Lower case, with one kind of apostrophe.
fn normalise(text: &str) -> String {
    text.to_lowercase().replace(['’', '‘'], "'")
}

/// The words of a text: runs of letters, digits, `'` and `-`, without a possessive `'s`.
fn tokens(text: &str) -> Vec<String> {
    normalise(text)
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'))
        .filter_map(|run| {
            let word = run.trim_matches(['\'', '-']);
            let word = word.strip_suffix("'s").unwrap_or(word);
            (!word.is_empty()).then(|| word.to_owned())
        })
        .collect()
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u')
}

fn is_consonant(c: char) -> bool {
    c.is_ascii_alphabetic() && !is_vowel(c)
}

/// The token and its regular English endings. The token itself is first.
fn forms(token: &str) -> Vec<String> {
    let mut forms = vec![token.to_owned()];
    if token.chars().filter(|c| c.is_alphabetic()).count() < 3 {
        return forms;
    }
    forms.extend(["s", "es", "d", "ed", "ing"].map(|ending| format!("{token}{ending}")));
    if let Some(stem) = token.strip_suffix('e') {
        forms.push(format!("{stem}ing"));
    }
    if let Some(stem) = token.strip_suffix('y')
        && stem.chars().next_back().is_some_and(is_consonant)
    {
        forms.extend([format!("{stem}ies"), format!("{stem}ied")]);
    }
    let mut back = token.chars().rev();
    if let (Some(last), Some(middle), Some(first)) = (back.next(), back.next(), back.next())
        && is_consonant(first)
        && is_vowel(middle)
        && is_consonant(last)
        && !matches!(last, 'w' | 'x' | 'y')
    {
        forms.extend([format!("{token}{last}ed"), format!("{token}{last}ing")]);
    }
    forms
}

/// A word or a phrase to look for, with the forms each of its tokens accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// Per token the accepted words; only the first and the last token take endings.
    accepted: Vec<Vec<String>>,
}

impl Search {
    /// `None` when `word` is too long, has no letter or has too many words.
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.trim();
        if word.chars().count() > MAX_WORD_CHARS || !word.chars().any(char::is_alphabetic) {
            return None;
        }
        let words = tokens(word);
        if words.is_empty() || words.len() > MAX_TOKENS {
            return None;
        }
        let last = words.len() - 1;
        let accepted = words
            .into_iter()
            .enumerate()
            .map(|(index, token)| {
                if index == 0 || index == last {
                    forms(&token)
                } else {
                    vec![token]
                }
            })
            .collect();
        Some(Self { accepted })
    }

    /// Whether the sentence says the word or the phrase.
    pub fn matches(&self, sentence: &str) -> bool {
        tokens(sentence).windows(self.accepted.len()).any(|window| {
            window
                .iter()
                .zip(&self.accepted)
                .all(|(token, forms)| forms.contains(token))
        })
    }

    /// A case-sensitive SQL regex (`~`) for a sentence in lower case with plain apostrophes: the
    /// words in a row, read the way [`Search::matches`] reads them, so that a sentence that does
    /// not say them takes no place among the sections searched. Forms hold only letters, digits,
    /// `'` and `-`, none of them special outside brackets, so nothing is escaped; keep it that way.
    pub fn sql_pattern(&self) -> String {
        // Ends a word: anything but a letter, a digit, an apostrophe or a hyphen.
        const BREAK: &str = "[^[:alnum:]'-]";
        // What may follow a word and is not part of it: a possessive, quotes, hyphens.
        const TAIL: &str = "('s)?['-]*";
        let words: Vec<String> = self
            .accepted
            .iter()
            .map(|forms| format!("({})", forms.join("|")))
            .collect();
        let words = words.join(&format!("{TAIL}{BREAK}[^[:alnum:]]*"));
        format!("(^|{BREAK})['-]*{words}{TAIL}($|{BREAK})")
    }
}

/// The sentences a learner can hear, like [`build`], with their source marks trimmed to the audio
/// that a cut keeps. A file of unknown length counts as endless, so that its sentences are not
/// taken for cut away.
pub fn heard(
    content: &SectionContent,
    transcript_ids: &BTreeMap<(i32, TranscriptSource), Uuid>,
) -> Vec<SentenceOut> {
    let mut content = content.clone();
    for file in &mut content.audio {
        file.duration_ms.get_or_insert(i32::MAX);
    }
    let mut sentences = build(&content, transcript_ids);
    for sentence in &mut sentences {
        let (from, to) = kept_range(&content, sentence.part);
        sentence.source_start_ms = sentence.source_start_ms.max(from);
        sentence.source_end_ms = sentence.source_end_ms.min(to);
    }
    sentences
}

/// The source range of `part` that is still played; everything when the part has no audio plan.
/// Silences are inserted between source times, so they change nothing here.
fn kept_range(content: &SectionContent, part: i32) -> (i32, i32) {
    let segments = plan(&content.audio, &content.audio_edits, part).segments;
    let from = segments.iter().find_map(|segment| segment.source_start_ms);
    let to = segments
        .iter()
        .rev()
        .find_map(|segment| segment.source_end_ms);
    let ms = |value: Option<i64>| value.and_then(|value| i32::try_from(value).ok());
    (ms(from).unwrap_or(0), ms(to).unwrap_or(i32::MAX))
}

/// A sentence inside one audio file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub file_id: Uuid,
    pub start_ms: i32,
    pub end_ms: i32,
}

/// Where the source marks of a sentence are heard among the files of `part`, which lie end to
/// end. `None` when it starts past the last file. Nothing is known past a file of unknown length,
/// so no later file is ever chosen.
pub fn place(audio: &[AudioFile], part: i32, start_ms: i32, end_ms: i32) -> Option<Placed> {
    let mut files: Vec<&AudioFile> = audio.iter().filter(|file| file.part == part).collect();
    files.sort_by_key(|file| file.position);
    let mut offset: i64 = 0;
    for file in files {
        let start = i64::from(start_ms) - offset;
        let mut end = i64::from(end_ms) - offset;
        if let Some(duration) = file.duration_ms.map(i64::from) {
            if start >= duration {
                offset += duration;
                continue;
            }
            end = end.min(duration);
        }
        return Some(Placed {
            file_id: file.file_id,
            start_ms: i32::try_from(start).ok()?,
            end_ms: i32::try_from(end).ok()?,
        });
    }
    None
}

/// Puts `items` in an order decided by `seed` and the key of each item.
pub fn shuffle<T>(items: &mut [T], seed: Uuid, key: impl Fn(&T) -> Uuid) {
    items.sort_by_cached_key(|item| {
        let mut hash = Sha256::new();
        hash.update(seed.as_bytes());
        hash.update(key(item).as_bytes());
        <[u8; 32]>::from(hash.finalize())
    });
}

/// Takes at most `per_group` of each group, one per group in turn, up to `limit`.
pub fn spread<T>(groups: Vec<Vec<T>>, per_group: usize, limit: usize) -> Vec<T> {
    let mut groups: Vec<_> = groups
        .into_iter()
        .map(|group| group.into_iter().take(per_group))
        .collect();
    let mut taken = Vec::new();
    for _ in 0..per_group {
        for group in &mut groups {
            if taken.len() == limit {
                return taken;
            }
            taken.extend(group.next());
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::super::tree::{AudioEdit, EditKind, Sentence, Transcript};
    use super::*;

    fn search(word: &str) -> Search {
        Search::parse(word).unwrap_or_else(|| panic!("{word} is refused"))
    }

    #[test]
    fn f07_r05_a_word_matches_whole_words_and_regular_endings() {
        let study = search("study");
        for sentence in [
            "I study here.",
            "Studies take time",
            "She studied, then left.",
            "Studying is fun!",
        ] {
            assert!(study.matches(sentence), "{sentence}");
        }
        assert!(!study.matches("A student came."));
        let art = search("Art");
        assert!(art.matches("Modern ART, mostly."));
        assert!(!art.matches("Start the artist."));
        assert!(search("curator").matches("Ask the curator’s assistant."));
        assert!(search("curator's").matches("Ask the curator."));
        assert!(search("stop").matches("The bus stopped."));
        assert!(search("stop").matches("Stopping is not allowed."));
        assert!(search("like").matches("liking it"));
        assert!(search("box").matches("two boxes"));
        assert!(search("study").matches("‘Study’ is the word"));
        // Short tokens have no forms.
        assert!(!search("go").matches("He goes home."));
        assert!(!search("make").matches("She made it."));
    }

    #[test]
    fn f07_r05_a_phrase_matches_consecutive_words_only() {
        let car_park = search("car park");
        assert!(car_park.matches("There are two car parks."));
        assert!(car_park.matches("The cars parked outside"));
        assert!(!car_park.matches("Leave the car in the park."));
        assert!(!car_park.matches("A park car."));
        // Endings apply to the first and the last token only.
        let three = search("take good care");
        assert!(three.matches("He takes good care."));
        assert!(!three.matches("He takes goods care."));
    }

    #[test]
    fn f07_r05_a_query_needs_a_letter_and_at_most_five_words() {
        for word in ["", "   ", "%", "123", "- '", "one two three four five six"] {
            assert_eq!(Search::parse(word), None, "{word:?}");
        }
        assert_eq!(Search::parse(&"a".repeat(MAX_WORD_CHARS + 1)), None);
        assert!(Search::parse(&format!("  {}  ", "a".repeat(MAX_WORD_CHARS))).is_some());
        assert!(Search::parse("one two three four five").is_some());
    }

    #[test]
    fn f07_r05_the_sql_pattern_asks_for_the_whole_words_in_a_row() {
        assert_eq!(
            search("Go").sql_pattern(),
            "(^|[^[:alnum:]'-])['-]*(go)('s)?['-]*($|[^[:alnum:]'-])"
        );
        assert_eq!(
            search("go to it").sql_pattern(),
            "(^|[^[:alnum:]'-])['-]*(go)('s)?['-]*[^[:alnum:]'-][^[:alnum:]]*\
             (to)('s)?['-]*[^[:alnum:]'-][^[:alnum:]]*(it)('s)?['-]*($|[^[:alnum:]'-])"
        );
        assert!(
            search("box")
                .sql_pattern()
                .contains("(box|boxs|boxes|boxd|boxed|boxing)")
        );
    }

    fn file(position: i32, duration_ms: Option<i32>) -> AudioFile {
        AudioFile {
            part: 1,
            position,
            file_id: Uuid::from_u128(u128::try_from(position).unwrap()),
            duration_ms,
        }
    }

    fn placed(position: i32, start_ms: i32, end_ms: i32) -> Placed {
        Placed {
            file_id: Uuid::from_u128(u128::try_from(position).unwrap()),
            start_ms,
            end_ms,
        }
    }

    #[test]
    fn f07_r05_a_sentence_is_placed_inside_one_file() {
        let files = [file(2, Some(60_000)), file(1, Some(60_000))];
        assert_eq!(
            place(&files, 1, 70_000, 73_000),
            Some(placed(2, 10_000, 13_000))
        );
        assert_eq!(
            place(&files, 1, 59_000, 62_000),
            Some(placed(1, 59_000, 60_000))
        );
        assert_eq!(place(&files, 1, 120_000, 121_000), None);
        assert_eq!(place(&files, 2, 0, 1_000), None);
    }

    #[test]
    fn f07_r05_a_file_of_unknown_length_ends_what_can_be_placed() {
        let files = [file(1, Some(10_000)), file(2, None), file(3, Some(10_000))];
        assert_eq!(
            place(&files, 1, 30_000, 90_000),
            Some(placed(2, 20_000, 80_000))
        );
        assert_eq!(
            place(&files, 1, 9_000, 11_000),
            Some(placed(1, 9_000, 10_000))
        );
        // A file of unknown length swallows everything after its start: the third is never used.
        assert_eq!(
            place(&files, 1, 100_000, 101_000),
            Some(placed(2, 90_000, 91_000))
        );
    }

    #[test]
    fn f07_r05_a_file_of_unknown_length_does_not_hide_its_sentences() {
        let content = SectionContent {
            audio: vec![file(1, None)],
            transcripts: vec![Transcript {
                part: 1,
                source: TranscriptSource::Book,
                revision: 1,
                sentences: vec![Sentence {
                    text: "kept".to_owned(),
                    speaker: None,
                    start_ms: Some(1_000),
                    end_ms: Some(2_000),
                    underlined: false,
                    words: Vec::new(),
                }],
            }],
            ..SectionContent::default()
        };
        let ids = BTreeMap::from([((1, TranscriptSource::Book), Uuid::nil())]);
        assert!(build(&content, &ids).is_empty());
        assert_eq!(heard(&content, &ids).len(), 1);
    }

    #[test]
    fn f07_r05_marks_are_trimmed_to_the_audio_a_cut_keeps() {
        let sentence = |text: &str, start: i32, end: i32| Sentence {
            text: text.to_owned(),
            speaker: None,
            start_ms: Some(start),
            end_ms: Some(end),
            underlined: false,
            words: Vec::new(),
        };
        let edit = |seq: i32, kind: EditKind| AudioEdit {
            part: 1,
            seq,
            kind,
            start_ms: None,
            end_ms: None,
            at_ms: None,
            duration_ms: None,
            undone: false,
        };
        let content = SectionContent {
            audio: vec![file(1, Some(60_000)), file(2, None)],
            audio_edits: vec![
                AudioEdit {
                    start_ms: Some(5_000),
                    end_ms: Some(70_000),
                    ..edit(1, EditKind::Cut)
                },
                // A silence moves nothing on the source timeline.
                AudioEdit {
                    at_ms: Some(6_000),
                    duration_ms: Some(3_000),
                    ..edit(2, EditKind::Silence)
                },
            ],
            transcripts: vec![Transcript {
                part: 1,
                source: TranscriptSource::Book,
                revision: 1,
                sentences: vec![
                    sentence("head", 4_000, 8_000),
                    sentence("tail", 68_000, 72_000),
                ],
            }],
            ..SectionContent::default()
        };
        let ids = BTreeMap::from([((1, TranscriptSource::Book), Uuid::nil())]);
        let marks: Vec<(i32, i32)> = heard(&content, &ids)
            .iter()
            .map(|heard| (heard.source_start_ms, heard.source_end_ms))
            .collect();
        assert_eq!(marks, [(5_000, 8_000), (68_000, 70_000)]);
    }

    #[test]
    fn f07_r05_matches_are_capped_and_taken_in_turn() {
        let groups = vec![vec![1, 2, 3, 4], vec![5], vec![6, 7, 8, 9]];
        assert_eq!(spread(groups.clone(), 3, 50), [1, 5, 6, 2, 7, 3, 8]);
        assert_eq!(spread(groups, 3, 4), [1, 5, 6, 2]);
    }

    #[test]
    fn f07_r05_the_shuffle_keeps_the_items() {
        let mut items: Vec<u128> = (0..20).collect();
        shuffle(&mut items, Uuid::now_v7(), |item| Uuid::from_u128(*item));
        let mut sorted = items.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
        assert_ne!(items, sorted);
    }
}
