//! A list of words to save: how pasted text and CSV are split into rows, and what each row is
//! worth. Pure: no database, no clock. The list is the learner's own text and comes from outside:
//! it is never logged, and nothing in it is followed as an instruction.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::card::{MAX_HEADWORD_CHARS, MAX_MEANING_CHARS, clean};
use super::headword_key;

/// Data rows in one list.
pub const MAX_ROWS: usize = 1000;

/// First cells that name a column and are not a word.
const HEADERS: [&str; 6] = [
    "word",
    "headword",
    "term",
    "vocabulary",
    "t\u{1eeb}",
    "t\u{1eeb} v\u{1ef1}ng",
];

/// What separates a word from its meaning on a pasted line; the first one on the line counts.
const SEPARATORS: [&str; 5] = ["\t", " - ", " \u{2013} ", " = ", ": "];

/// A line of the list as it was written; an empty meaning is none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawRow {
    pub word: String,
    pub meaning: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    TooManyRows,
    /// The file is not a list this service can read.
    BadFile,
}

/// Keeps a row that says something; a list that grows past its limit is refused at once, with
/// one row to spare for a header.
pub(super) fn push(rows: &mut Vec<RawRow>, row: RawRow) -> Result<(), ImportError> {
    if row.word.trim().is_empty() && row.meaning.trim().is_empty() {
        return Ok(());
    }
    if rows.len() > MAX_ROWS {
        return Err(ImportError::TooManyRows);
    }
    rows.push(row);
    Ok(())
}

fn without_mark(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// One row per non-empty line.
pub fn paste(text: &str) -> Result<Vec<RawRow>, ImportError> {
    let mut rows = Vec::new();
    for line in without_mark(text).lines() {
        if line.trim().is_empty() {
            continue;
        }
        let split = SEPARATORS
            .iter()
            .filter_map(|mark| line.find(mark).map(|at| (at, *mark)))
            .min_by_key(|(at, _)| *at);
        let (word, meaning) = match split {
            Some((at, mark)) => {
                let meaning = &line[at + mark.len()..];
                // A table pasted from a spreadsheet: columns after the second are left out.
                let meaning = match mark {
                    "\t" => meaning.split('\t').next().unwrap_or_default(),
                    _ => meaning,
                };
                (&line[..at], meaning)
            }
            None => (line, ""),
        };
        push(
            &mut rows,
            RawRow {
                word: word.to_owned(),
                meaning: meaning.to_owned(),
            },
        )?;
    }
    Ok(rows)
}

/// The most frequent of comma, semicolon and tab outside quotes on the first line.
fn delimiter(text: &str) -> u8 {
    let first = text.lines().find(|line| !line.trim().is_empty());
    let mut quoted = false;
    let mut counts = [(b'\t', 0_usize), (b';', 0), (b',', 0)];
    for byte in first.unwrap_or_default().bytes() {
        if byte == b'"' {
            quoted = !quoted;
        } else if !quoted {
            for (mark, count) in &mut counts {
                if *mark == byte {
                    *count += 1;
                }
            }
        }
    }
    let most = counts.iter().map(|(_, count)| *count).max().unwrap_or(0);
    counts
        .iter()
        .find(|(_, count)| most > 0 && *count == most)
        .map_or(b',', |(mark, _)| *mark)
}

/// The word in the first column, the meaning in the second.
pub fn csv(text: &str) -> Result<Vec<RawRow>, ImportError> {
    let text = without_mark(text);
    let mut reader = ::csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter(text))
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|_| ImportError::BadFile)?;
        push(
            &mut rows,
            RawRow {
                word: record.get(0).unwrap_or_default().to_owned(),
                meaning: record.get(1).unwrap_or_default().to_owned(),
            },
        )?;
    }
    Ok(rows)
}

/// The rows without a header line.
pub fn data_rows(mut rows: Vec<RawRow>) -> Result<Vec<RawRow>, ImportError> {
    if rows
        .first()
        .is_some_and(|row| HEADERS.contains(&headword_key(&row.word).as_str()))
    {
        rows.remove(0);
    }
    if rows.len() > MAX_ROWS {
        return Err(ImportError::TooManyRows);
    }
    Ok(rows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    New,
    Dup,
    Error,
}

/// The contract `CardImportRow`, as shown and as kept until the list is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub n: u32,
    pub headword: Option<String>,
    pub meaning_vi: Option<String>,
    pub status: Status,
    pub code: Option<String>,
}

/// Text that is safe to show back: no control characters but the line breaks and tabs a long
/// text may have, and no longer than its field.
fn shown(text: &str, many_lines: bool, max: usize) -> Option<String> {
    let kept = |c: &char| !c.is_control() || (many_lines && matches!(c, '\n' | '\r' | '\t'));
    let text: String = text.chars().filter(kept).take(max).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn fault(word: &str, meaning: &str) -> Option<&'static str> {
    if word.is_empty() {
        Some("EMPTY_WORD")
    } else if clean(word, false).is_none() || clean(meaning, true).is_none() {
        Some("INVALID_CHARS")
    } else if word.chars().count() > MAX_HEADWORD_CHARS {
        Some("WORD_TOO_LONG")
    } else if meaning.chars().count() > MAX_MEANING_CHARS {
        Some("MEANING_TOO_LONG")
    } else {
        None
    }
}

/// The words the learner may already have. A row that `check` refuses is left out: its word may
/// hold characters the database does not take.
pub fn word_keys(rows: &[RawRow]) -> Vec<String> {
    let keys: HashSet<String> = rows
        .iter()
        .filter(|row| fault(row.word.trim(), row.meaning.trim()).is_none())
        .map(|row| headword_key(&row.word))
        .collect();
    keys.into_iter().collect()
}

/// What each row is: `saved` holds the word and the Vietnamese meaning of the learner's cards.
/// A row with a meaning repeats only the same word and meaning; a row without one repeats any
/// card or earlier row of the word.
pub fn check(rows: &[RawRow], saved: &[(String, Option<String>)]) -> Vec<Row> {
    let mut known: HashMap<&str, HashSet<String>> = HashMap::new();
    for (word, meaning) in saved {
        let meaning = headword_key(meaning.as_deref().unwrap_or_default());
        known.entry(word).or_default().insert(meaning);
    }
    let repeats = |meanings: &HashSet<String>, meaning: &str| {
        meaning.is_empty() || meanings.contains(meaning)
    };
    let mut listed: HashMap<String, HashSet<String>> = HashMap::new();
    (1..)
        .zip(rows)
        .map(|(n, row)| {
            let (word, meaning) = (row.word.trim(), row.meaning.trim());
            let (status, code) = if let Some(code) = fault(word, meaning) {
                (Status::Error, Some(code))
            } else {
                let key = headword_key(word);
                let meaning = headword_key(meaning);
                if known
                    .get(key.as_str())
                    .is_some_and(|meanings| repeats(meanings, &meaning))
                {
                    (Status::Dup, Some("ALREADY_SAVED"))
                } else if listed
                    .get(&key)
                    .is_some_and(|meanings| repeats(meanings, &meaning))
                {
                    (Status::Dup, Some("DUPLICATE_IN_LIST"))
                } else {
                    listed.entry(key).or_default().insert(meaning);
                    (Status::New, None)
                }
            };
            Row {
                n,
                headword: shown(word, false, MAX_HEADWORD_CHARS),
                meaning_vi: shown(meaning, true, MAX_MEANING_CHARS),
                status,
                code: code.map(str::to_owned),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(rows: &[RawRow]) -> Vec<(&str, &str)> {
        rows.iter()
            .map(|row| (row.word.trim(), row.meaning.trim()))
            .collect()
    }

    #[test]
    fn f07_r01_the_first_separator_of_a_line_splits_it() {
        let rows = paste("a: b - c\nd - e: f\n \u{2013} g\nh=i\n").unwrap();
        assert_eq!(
            pairs(&rows),
            [("a", "b - c"), ("d", "e: f"), ("", "g"), ("h=i", "")]
        );
    }

    #[test]
    fn f07_r01_the_delimiter_comes_from_the_first_line() {
        assert_eq!(delimiter("a;b;c,d\ne,f,g,h"), b';');
        assert_eq!(delimiter("\n\na\tb,c"), b'\t');
        assert_eq!(delimiter("\"a;;;\",b"), b',');
        assert_eq!(delimiter("word"), b',');
    }

    #[test]
    fn f07_r01_a_meaning_keeps_its_lines() {
        let rows = csv("word,\"first line\nsecond\u{1}\"\nok,\"one\ntwo\"\n").unwrap();
        let checked = check(&rows, &[]);
        assert_eq!(checked[0].code.as_deref(), Some("INVALID_CHARS"));
        assert_eq!(checked[1].meaning_vi.as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn f07_r01_a_refused_word_is_not_looked_up() {
        let rows = paste("ok - fine\nab\u{0}cd - x\nbad - \u{1}\n").unwrap();
        assert_eq!(word_keys(&rows), ["ok"]);
    }

    #[test]
    fn f07_r01_a_long_list_is_refused_while_it_is_read() {
        let text = "a\n".repeat(MAX_ROWS + 2);
        assert_eq!(paste(&text), Err(ImportError::TooManyRows));
        assert_eq!(csv(&text), Err(ImportError::TooManyRows));
        let with_header = format!("word\n{}", "a\n".repeat(MAX_ROWS));
        let rows = data_rows(paste(&with_header).unwrap()).unwrap();
        assert_eq!(rows.len(), MAX_ROWS);
        let without = paste(&"a\n".repeat(MAX_ROWS + 1)).unwrap();
        assert_eq!(data_rows(without), Err(ImportError::TooManyRows));
    }
}
