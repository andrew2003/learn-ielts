//! Puts times on the sentences of a book from the words a speech engine heard. The book text is
//! the standard and is never changed; only a start, an end and a match ratio come out.
//!
//! The matching follows the "longest common block, then recurse on both sides" rule: anchors are
//! blocks of two or more tokens, then single tokens are added inside the gaps between anchors.

use std::collections::HashMap;

use super::tokens::tokenize;
use super::transcript::Word;

/// A sentence whose ratio is below this is flagged for the owner.
pub const LOW_MATCH: f64 = 0.60;
const MIN_ANCHOR: usize = 2;
const DEFAULT_TOKEN_MS: f64 = 350.0;

/// One token of the speech, with the time of the word it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct SttToken {
    pub token: String,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// A word may give several tokens (`12` is `twelve`, `7.30` is two): its time is shared evenly.
pub fn stt_tokens(words: &[Word]) -> Vec<SttToken> {
    let mut out = Vec::new();
    for word in words {
        let parts = tokenize(&word.text);
        if parts.is_empty() {
            continue;
        }
        let start = word.start_ms as f64;
        let span = (word.end_ms as f64 - start) / parts.len() as f64;
        for (index, token) in parts.into_iter().enumerate() {
            out.push(SttToken {
                token,
                start_ms: start + span * index as f64,
                end_ms: start + span * (index + 1) as f64,
            });
        }
    }
    out
}

/// The longest block of equal values in `a[a0..a1]` and `b[b0..b1]`; the lowest `a` start wins a
/// tie, then the lowest `b` start. Memory is one row of the shorter side's length.
fn longest(
    a: &[u32],
    b: &[u32],
    a0: usize,
    a1: usize,
    b0: usize,
    b1: usize,
) -> (usize, usize, usize) {
    let width = b1 - b0;
    let mut previous = vec![0usize; width + 1];
    let mut current = vec![0usize; width + 1];
    let (mut best_i, mut best_j, mut best) = (a0, b0, 0usize);
    for (i, left) in a.iter().enumerate().take(a1).skip(a0) {
        for j in 0..width {
            if *left == b[b0 + j] {
                let run = previous[j] + 1;
                current[j + 1] = run;
                if run > best {
                    best = run;
                    best_i = i + 1 - run;
                    best_j = b0 + j + 1 - run;
                }
            } else {
                current[j + 1] = 0;
            }
        }
        std::mem::swap(&mut previous, &mut current);
    }
    (best_i, best_j, best)
}

/// Every matching block of at least `min_size`, ordered by position in `a`.
fn blocks(
    a: &[u32],
    b: &[u32],
    range: (usize, usize, usize, usize),
    min_size: usize,
) -> Vec<(usize, usize, usize)> {
    let mut found = Vec::new();
    let mut queue = vec![range];
    while let Some((a0, a1, b0, b1)) = queue.pop() {
        if a0 >= a1 || b0 >= b1 {
            continue;
        }
        let (i, j, size) = longest(a, b, a0, a1, b0, b1);
        if size == 0 {
            continue;
        }
        if size >= min_size {
            found.push((i, j, size));
        }
        queue.push((a0, i, b0, j));
        queue.push((i + size, a1, j + size, b1));
    }
    found.sort_unstable();
    found
}

/// For each book token, the index of the speech token it matched.
pub fn match_map(book: &[u32], stt: &[u32]) -> Vec<Option<usize>> {
    let mut mapping = vec![None; book.len()];
    if book.is_empty() || stt.is_empty() {
        return mapping;
    }
    let anchors = blocks(book, stt, (0, book.len(), 0, stt.len()), MIN_ANCHOR);
    for &(i, j, size) in &anchors {
        for k in 0..size {
            mapping[i + k] = Some(j + k);
        }
    }
    let mut edges = vec![(0, 0, 0)];
    edges.extend(anchors);
    edges.push((book.len(), stt.len(), 0));
    for pair in edges.windows(2) {
        let (a, b, size) = pair[0];
        let (next_a, next_b, _) = pair[1];
        let (a0, b0) = (a + size, b + size);
        if next_a > a0 && next_b > b0 && next_b - b0 <= 2 * (next_a - a0) + 3 {
            for (i, j, len) in blocks(book, stt, (a0, next_a, b0, next_b), 1) {
                for k in 0..len {
                    mapping[i + k] = Some(j + k);
                }
            }
        }
    }
    mapping
}

/// What the matching found for one sentence.
#[derive(Debug, Clone, PartialEq)]
pub struct Aligned {
    pub start_ms: u64,
    pub end_ms: u64,
    pub match_ratio: f64,
    pub low_match: bool,
}

fn intern(map: &mut HashMap<String, u32>, token: &str) -> u32 {
    let next = u32::try_from(map.len()).unwrap_or(u32::MAX);
    *map.entry(token.to_owned()).or_insert(next)
}

/// Times of the sentences of one part. `sentences` are the book texts in order; `duration_ms`
/// is the length of the audio, which no time may pass.
pub fn align_part(sentences: &[String], words: &[Word], duration_ms: u64) -> Vec<Aligned> {
    let stt = stt_tokens(words);
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut book: Vec<u32> = Vec::new();
    let mut counts: Vec<usize> = Vec::with_capacity(sentences.len());
    for text in sentences {
        let tokens = tokenize(text);
        counts.push(tokens.len());
        book.extend(tokens.iter().map(|t| intern(&mut ids, t)));
    }
    let stt_ids: Vec<u32> = stt.iter().map(|t| intern(&mut ids, &t.token)).collect();
    let mapping = match_map(&book, &stt_ids);

    let mut previous: Vec<Option<usize>> = vec![None; book.len()];
    let mut last = None;
    for (i, slot) in previous.iter_mut().enumerate() {
        *slot = last;
        if mapping[i].is_some() {
            last = Some(i);
        }
    }
    let mut next: Vec<Option<usize>> = vec![None; book.len()];
    let mut following = None;
    for i in (0..book.len()).rev() {
        next[i] = following;
        if mapping[i].is_some() {
            following = Some(i);
        }
    }
    let ceiling = duration_ms as f64;
    let time_of = |i: usize, start: bool| -> f64 {
        if let Some(j) = mapping[i] {
            return if start {
                stt[j].start_ms
            } else {
                stt[j].end_ms
            };
        }
        let at = |k: usize, from_start: bool| {
            mapping[k].map_or(0.0, |j| {
                if from_start {
                    stt[j].start_ms
                } else {
                    stt[j].end_ms
                }
            })
        };
        match (previous[i], next[i]) {
            (Some(p), Some(n)) => {
                let (t0, t1) = (at(p, false), at(n, true));
                t0 + (t1 - t0) * (i - p) as f64 / (n - p) as f64
            }
            (None, Some(n)) => (at(n, true) - (n - i) as f64 * DEFAULT_TOKEN_MS).max(0.0),
            (Some(p), None) => at(p, false) + (i - p) as f64 * DEFAULT_TOKEN_MS,
            (None, None) => 0.0,
        }
    };

    let mut result = Vec::with_capacity(sentences.len());
    let (mut floor, mut position) = (0.0_f64, 0usize);
    for count in counts {
        if count == 0 {
            let at = floor.clamp(0.0, ceiling).round() as u64;
            result.push(Aligned {
                start_ms: at,
                end_ms: at,
                match_ratio: 0.0,
                low_match: true,
            });
            continue;
        }
        let (first, last) = (position, position + count - 1);
        position += count;
        let matched = (first..=last).filter(|i| mapping[*i].is_some()).count();
        let start = floor.max(time_of(first, true)).clamp(0.0, ceiling);
        let end = time_of(last, false).max(start).clamp(0.0, ceiling);
        floor = start;
        let ratio = (matched as f64 / count as f64 * 1000.0).round() / 1000.0;
        result.push(Aligned {
            start_ms: start.round() as u64,
            end_ms: end.round() as u64,
            match_ratio: ratio,
            low_match: ratio < LOW_MATCH,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(text: &str) -> Vec<u32> {
        text.split_whitespace()
            .map(|w| u32::from(w.as_bytes()[0]))
            .collect()
    }

    fn matched(book: &str, stt: &str) -> usize {
        match_map(&ids(book), &ids(stt)).iter().flatten().count()
    }

    #[test]
    fn f01_r27_matching_blocks() {
        assert_eq!(matched("a b c d e", "a b c d e"), 5);
        assert_eq!(matched("a b c d e", "a b c x d e"), 5);
        assert_eq!(matched("a b c x d e", "a b c d e"), 5);
        assert_eq!(matched("a b c d e f", "d e f a b c"), 3);
        assert_eq!(matched("", "a b"), 0);
        assert_eq!(matched("a b", ""), 0);
        assert_eq!(matched("a b c", "x y z"), 0);
    }

    #[test]
    fn f01_r27_a_tie_takes_the_lowest_book_position() {
        let map = match_map(&ids("a b x a b"), &ids("a b"));
        assert_eq!(map, vec![Some(0), Some(1), None, None, None]);
    }

    fn word(text: &str, start: u64, end: u64) -> Word {
        Word {
            text: text.to_owned(),
            start_ms: start,
            end_ms: end,
            confidence: 0.9,
        }
    }

    #[test]
    fn f01_r27_a_number_word_shares_its_time() {
        let tokens = stt_tokens(&[word("7.30", 1000, 2000)]);
        assert_eq!(tokens.len(), 2);
        assert!((tokens[0].end_ms - 1500.0).abs() < 1e-9);
        assert!((tokens[1].start_ms - 1500.0).abs() < 1e-9);
    }

    #[test]
    fn f01_r27_no_words_flags_every_sentence() {
        let out = align_part(&["Hello there.".to_owned(), "...".to_owned()], &[], 5000);
        assert!(out.iter().all(|a| a.low_match && a.match_ratio == 0.0));
        assert!(out.iter().all(|a| a.start_ms == 0 && a.end_ms == 0));
    }
}
