//! Sentences of a transcript the owner pasted for a part that only has an embedded video
//! (F01-R24). The text may come from the transcript panel of YouTube, where a line that holds
//! only a time starts the text under it. Pure: no database, no clock.

use super::stt_transcript::{MAX_WORDS, ends_sentence};
use super::transcript_edit::respell;
use super::tree::Sentence;

/// The pasted text, after trimming.
pub const MAX_CHARS: usize = 200_000;
pub const MAX_SENTENCES: usize = 2_000;
/// A sentence holds 1 to this many characters.
pub const MAX_SENTENCE_CHARS: usize = 1_000;
/// No mark may reach past six hours.
pub const MAX_MS: i64 = 21_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteError {
    /// Nothing to cut into sentences.
    Empty,
    TooLarge,
}

impl PasteError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "INVALID",
            Self::TooLarge => "TOO_LARGE",
        }
    }
}

/// `m:ss`, `mm:ss` or `h:mm:ss`, alone on its line, optionally in square brackets.
fn stamp(line: &str) -> Option<i64> {
    let line = line.trim();
    let inner = match (line.strip_prefix('['), line.strip_suffix(']')) {
        (Some(rest), Some(_)) => rest.strip_suffix(']')?,
        (None, None) => line,
        _ => return None,
    }
    .trim();
    let parts: Vec<&str> = inner.split(':').collect();
    let digits = |text: &str, min: usize, max: usize| -> Option<i64> {
        let ok = (min..=max).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        if ok { text.parse().ok() } else { None }
    };
    let (hours, minutes, seconds) = match parts.as_slice() {
        [m, s] => (0, digits(m, 1, 3)?, digits(s, 2, 2)?),
        [h, m, s] => (digits(h, 1, 2)?, digits(m, 2, 2)?, digits(s, 2, 2)?),
        _ => return None,
    };
    if seconds > 59 || (parts.len() == 3 && minutes > 59) {
        return None;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * 1_000)
}

struct Block {
    start: Option<i64>,
    text: String,
}

fn blocks(text: &str) -> Vec<Block> {
    let normalised = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = vec![Block {
        start: None,
        text: String::new(),
    }];
    for line in normalised.lines() {
        if let Some(start) = stamp(line) {
            blocks.push(Block {
                start: Some(start),
                text: String::new(),
            });
            continue;
        }
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            continue;
        }
        if let Some(block) = blocks.last_mut() {
            if !block.text.is_empty() {
                block.text.push(' ');
            }
            block.text.push_str(&line);
        }
    }
    blocks
}

/// The words of `text` in sentences: after a word that ends one, at [`MAX_WORDS`] words and
/// before a sentence would pass [`MAX_SENTENCE_CHARS`].
fn cut(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut length = 0usize;
    for word in text.split_whitespace() {
        let word: String = word.chars().take(MAX_SENTENCE_CHARS).collect();
        let word_chars = word.chars().count();
        if !current.is_empty() && length + 1 + word_chars > MAX_SENTENCE_CHARS {
            out.push(current.join(" "));
            current.clear();
            length = 0;
        }
        length += usize::from(!current.is_empty()) + word_chars;
        let ends = ends_sentence(&word);
        current.push(word);
        if ends || current.len() >= MAX_WORDS {
            out.push(current.join(" "));
            current.clear();
            length = 0;
        }
    }
    if !current.is_empty() {
        out.push(current.join(" "));
    }
    out
}

fn to_ms(value: i64) -> Option<i32> {
    i32::try_from(value).ok()
}

/// Each block with the start it keeps and the end it gets: a start that does not come after the
/// last good one, or that reaches past [`MAX_MS`], is dropped, and a block ends where the next
/// good start begins. A block with no end has no marks.
fn spans(blocks: &[Block]) -> Vec<Option<(i64, i64)>> {
    let mut last: Option<i64> = None;
    let good: Vec<Option<i64>> = blocks
        .iter()
        .map(|block| {
            let start = block
                .start
                .filter(|start| *start < MAX_MS && last.is_none_or(|last| *start > last))?;
            last = Some(start);
            Some(start)
        })
        .collect();
    (0..blocks.len())
        .map(|index| {
            let start = good[index]?;
            let end = good[index + 1..].iter().find_map(|next| *next)?;
            Some((start, end))
        })
        .collect()
}

/// The sentences of the pasted text, in order. Words have the confidence 1.0 (the owner gave
/// the text) and times spread evenly when the sentence has marks.
pub fn sentences(text: &str) -> Result<Vec<Sentence>, PasteError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(PasteError::Empty);
    }
    if text.chars().count() > MAX_CHARS {
        return Err(PasteError::TooLarge);
    }
    let blocks = blocks(text);
    let spans = spans(&blocks);
    let mut out: Vec<Sentence> = Vec::new();
    for (block, span) in blocks.iter().zip(spans) {
        let pieces = cut(&block.text);
        let total: i64 = pieces
            .iter()
            .map(|piece| i64::try_from(piece.split_whitespace().count()).unwrap_or(i64::MAX))
            .sum();
        let mut before = 0i64;
        for piece in pieces {
            let count = i64::try_from(piece.split_whitespace().count()).unwrap_or(0);
            let marks = span.and_then(|(start, end)| {
                let width = end - start;
                let from = start + width * before / total.max(1);
                let to = start + width * (before + count) / total.max(1);
                (from < to).then_some((to_ms(from)?, to_ms(to)?))
            });
            before += count;
            let (start_ms, end_ms) = marks.unzip();
            let words = respell(&[], start_ms, end_ms, &piece);
            out.push(Sentence {
                text: piece,
                speaker: None,
                start_ms,
                end_ms,
                underlined: false,
                words,
            });
            if out.len() > MAX_SENTENCES {
                return Err(PasteError::TooLarge);
            }
        }
    }
    if out.is_empty() {
        return Err(PasteError::Empty);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sentences: &[Sentence]) -> Vec<&str> {
        sentences.iter().map(|s| s.text.as_str()).collect()
    }

    fn marks(sentences: &[Sentence]) -> Vec<(Option<i32>, Option<i32>)> {
        sentences.iter().map(|s| (s.start_ms, s.end_ms)).collect()
    }

    #[test]
    fn f01_r24_text_without_times_is_cut_after_a_full_stop_and_has_no_marks() {
        let found = sentences("Good morning. Is this Mr. Brown? Yes! It is\nthe library.").unwrap();
        assert_eq!(
            texts(&found),
            [
                "Good morning.",
                "Is this Mr. Brown?",
                "Yes!",
                "It is the library."
            ]
        );
        assert!(
            found
                .iter()
                .all(|s| s.start_ms.is_none() && s.words.is_empty())
        );
    }

    #[test]
    fn f01_r24_a_long_run_of_words_is_cut_at_forty_words() {
        let text = vec!["word"; 95].join(" ");
        let found = sentences(&text).unwrap();
        let counts: Vec<usize> = found.iter().map(|s| s.text.split(' ').count()).collect();
        assert_eq!(counts, [40, 40, 15]);
    }

    #[test]
    fn f01_r24_a_sentence_never_passes_a_thousand_characters() {
        let text = vec!["abcdefghijklmnopqrstuvwxyz0123456789"; 39].join(" ");
        let found = sentences(&text).unwrap();
        assert!(found.len() >= 2);
        assert!(
            found
                .iter()
                .all(|s| s.text.chars().count() <= MAX_SENTENCE_CHARS)
        );
        let giant = "x".repeat(2_500);
        let found = sentences(&giant).unwrap();
        assert_eq!(found[0].text.chars().count(), MAX_SENTENCE_CHARS);
    }

    #[test]
    fn f01_r24_timestamp_lines_give_starts_and_ends_from_the_next_stamp() {
        let found =
            sentences("0:05\nGood morning everyone\n0:12\nThis is the library\n1:03:07\nGoodbye")
                .unwrap();
        assert_eq!(
            texts(&found),
            ["Good morning everyone", "This is the library", "Goodbye"]
        );
        assert_eq!(
            marks(&found),
            [
                (Some(5_000), Some(12_000)),
                (Some(12_000), Some(3_787_000)),
                (None, None)
            ]
        );
        let words = &found[0].words;
        assert_eq!(words.len(), 3);
        assert_eq!(words[0].start_ms, 5_000);
        assert_eq!(words[2].end_ms, 12_000);
        assert!(words.iter().all(|w| w.confidence == Some(1.0)));
    }

    #[test]
    fn f01_r24_brackets_and_windows_line_ends_are_understood() {
        let found = sentences("[0:01]\r\nHello there\r\n[0:04]\r\nBye now").unwrap();
        assert_eq!(marks(&found)[0], (Some(1_000), Some(4_000)));
        assert_eq!(texts(&found), ["Hello there", "Bye now"]);
    }

    #[test]
    fn f01_r24_a_time_out_of_order_or_equal_gives_no_marks_and_never_breaks_the_rule() {
        let found = sentences("0:10\nfirst\n0:10\nsecond\n0:04\nthird\n0:20\nfourth").unwrap();
        assert_eq!(
            marks(&found),
            [
                (Some(10_000), Some(20_000)),
                (None, None),
                (None, None),
                (None, None)
            ]
        );
        for sentence in &found {
            assert_eq!(sentence.start_ms.is_some(), sentence.end_ms.is_some());
            assert!(sentence.start_ms < sentence.end_ms || sentence.start_ms.is_none());
        }
    }

    #[test]
    fn f01_r24_a_time_past_six_hours_is_not_a_mark() {
        let found = sentences("0:05\nhello\n7:00:00\nlate").unwrap();
        assert_eq!(marks(&found), [(None, None), (None, None)]);
    }

    #[test]
    fn f01_r24_text_before_the_first_stamp_has_no_marks() {
        let found = sentences("Intro words\n0:05\nbody\n0:09\nend").unwrap();
        assert_eq!(
            marks(&found),
            [(None, None), (Some(5_000), Some(9_000)), (None, None)]
        );
    }

    #[test]
    fn f01_r24_a_stamp_block_longer_than_one_sentence_shares_its_time() {
        let found = sentences("0:00\nOne two. Three four.\n0:10\nEnd").unwrap();
        assert_eq!(
            marks(&found)[..2],
            [(Some(0), Some(5_000)), (Some(5_000), Some(10_000))]
        );
    }

    #[test]
    fn f01_r24_empty_and_oversized_text_is_refused() {
        assert_eq!(sentences("  \n "), Err(PasteError::Empty));
        assert_eq!(sentences("0:05\n0:09"), Err(PasteError::Empty));
        assert_eq!(sentences(&"a ".repeat(100_001)), Err(PasteError::TooLarge));
        let many = "Yes. ".repeat(2_001);
        assert_eq!(sentences(&many), Err(PasteError::TooLarge));
        assert_eq!(
            sentences(&"Yes. ".repeat(2_000)).map(|s| s.len()),
            Ok(2_000)
        );
    }
}
