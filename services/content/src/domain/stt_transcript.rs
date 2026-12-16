//! Sentences of a speech-to-text transcript (F01-R07). The engine gives words with times and a
//! confidence; the sentences are cut here, by a fixed rule, so the same words always give the same
//! sentences and no model is paid for it. Pure: no database, no clock.

use super::tree::{Sentence, Word};

/// A silence of at least this many milliseconds before a word ends the sentence before it.
pub const GAP_MS: i64 = 1_200;
/// A sentence never has more words than this.
pub const MAX_WORDS: usize = 40;
/// Words that end with a full stop and still do not end a sentence (compared in lower case).
pub const ABBREVIATIONS: [&str; 8] = ["mr", "mrs", "ms", "dr", "st", "no", "vs", "etc"];

/// One word as the speech engine gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct HeardWord {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub confidence: f32,
}

fn to_i32(value: i64) -> i32 {
    i32::try_from(value.max(0)).unwrap_or(i32::MAX)
}

pub(crate) fn ends_sentence(text: &str) -> bool {
    let trimmed = text.trim_end_matches(['"', '\'', ')', ']', '”', '’']);
    if trimmed.ends_with(['?', '!']) {
        return true;
    }
    match trimmed.strip_suffix('.') {
        None => false,
        Some(stem) => stem.is_empty() || !ABBREVIATIONS.contains(&stem.to_lowercase().as_str()),
    }
}

fn finish(words: &mut Vec<Word>, out: &mut Vec<Sentence>) {
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return;
    };
    let start_ms = first.start_ms;
    let end_ms = last.end_ms.max(start_ms.saturating_add(1));
    let text = words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    out.push(Sentence {
        text,
        speaker: None,
        start_ms: Some(start_ms),
        end_ms: Some(end_ms),
        underlined: false,
        words: std::mem::take(words),
    });
}

/// Cuts the words into sentences. A sentence ends after a word that ends with `.`, `?` or `!`
/// (not after an abbreviation such as `Mr.`), before a word that follows a silence of
/// [`GAP_MS`] or more, or at [`MAX_WORDS`] words. Words with no text are dropped.
pub fn sentences_from_words(words: &[HeardWord]) -> Vec<Sentence> {
    let mut out = Vec::new();
    let mut current: Vec<Word> = Vec::new();
    let mut previous_end: Option<i64> = None;
    for heard in words {
        let text = heard.text.trim();
        if text.is_empty() {
            continue;
        }
        if previous_end.is_some_and(|end| heard.start_ms.saturating_sub(end) >= GAP_MS) {
            finish(&mut current, &mut out);
        }
        let start_ms = to_i32(heard.start_ms);
        current.push(Word {
            text: text.to_owned(),
            start_ms,
            end_ms: to_i32(heard.end_ms).max(start_ms),
            confidence: Some(heard.confidence.clamp(0.0, 1.0)),
        });
        previous_end = Some(heard.end_ms);
        if ends_sentence(text) || current.len() >= MAX_WORDS {
            finish(&mut current, &mut out);
        }
    }
    finish(&mut current, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start_ms: i64, end_ms: i64, confidence: f32) -> HeardWord {
        HeardWord {
            text: text.to_owned(),
            start_ms,
            end_ms,
            confidence,
        }
    }

    fn run(texts: &[&str]) -> Vec<HeardWord> {
        texts
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let start = i64::try_from(i).unwrap_or(0) * 300;
                word(text, start, start + 250, 0.9)
            })
            .collect()
    }

    fn texts(sentences: &[Sentence]) -> Vec<&str> {
        sentences.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn f01_r07_words_become_sentences_by_punctuation_gap_and_length() {
        let heard = run(&[
            "Hello.", "Is", "it", "you?", "Yes!", "Mr.", "Smith", "agrees.",
        ]);
        assert_eq!(
            texts(&sentences_from_words(&heard)),
            ["Hello.", "Is it you?", "Yes!", "Mr. Smith agrees."]
        );

        let mut gapped = run(&["one", "two", "three", "four"]);
        gapped[2].start_ms = gapped[1].end_ms + 1_200;
        gapped[3].start_ms = gapped[2].end_ms + 1_199;
        assert_eq!(
            texts(&sentences_from_words(&gapped)),
            ["one two", "three four"]
        );

        let long: Vec<String> = (0..41).map(|i| format!("w{i}")).collect();
        let long_refs: Vec<&str> = long.iter().map(String::as_str).collect();
        let cut = sentences_from_words(&run(&long_refs));
        assert_eq!(
            cut.iter().map(|s| s.words.len()).collect::<Vec<_>>(),
            [40, 1]
        );
        assert!(sentences_from_words(&[]).is_empty());
    }

    #[test]
    fn f01_r07_abbreviations_and_quotes_are_read_by_one_rule() {
        let heard = run(&[
            "Dr.", "Who", "said", "\"no.\"", "Etc.", "Fine", "etc.", "Next",
        ]);
        assert_eq!(
            texts(&sentences_from_words(&heard)),
            ["Dr. Who said \"no.\"", "Etc. Fine etc. Next"]
        );
    }

    #[test]
    fn f01_r07_times_and_confidence_are_kept() {
        let heard = vec![
            word("Good", 1_000, 1_400, 0.59),
            word("morning.", 1_450, 2_000, 0.97),
        ];
        let sentences = sentences_from_words(&heard);
        assert_eq!(sentences.len(), 1);
        let sentence = &sentences[0];
        assert_eq!(
            (sentence.start_ms, sentence.end_ms),
            (Some(1_000), Some(2_000))
        );
        assert_eq!(sentence.speaker, None);
        assert!(!sentence.underlined);
        assert_eq!(sentence.words[0].confidence, Some(0.59));
        assert_eq!(
            (sentence.words[1].start_ms, sentence.words[1].end_ms),
            (1_450, 2_000)
        );
    }

    #[test]
    fn f01_r07_a_sentence_always_has_room_for_its_times() {
        let sentences = sentences_from_words(&[word("Oh.", 500, 500, 0.8)]);
        assert_eq!(sentences[0].start_ms, Some(500));
        assert_eq!(sentences[0].end_ms, Some(501));
        assert_eq!(sentences[0].words[0].end_ms, 500);
    }
}
