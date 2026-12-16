//! The CEFR word lists (CEFR-J, Octanove): CSV with `headword`, `pos` and `CEFR` columns; a
//! headword may list spellings as `a/b`.

use super::{Entry, Line, MAX_WORD_CHARS, part_of_speech};

pub const LEVELS: [&str; 6] = ["A1", "A2", "B1", "B2", "C1", "C2"];

/// Where the three columns are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Columns {
    headword: usize,
    pos: usize,
    level: usize,
}

/// The fields of one line; quoted fields may hold commas and doubled quotes.
fn fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
            }
            '"' => {
                quoted = !quoted;
                continue;
            }
            ',' if !quoted => {
                fields.push(String::new());
                continue;
            }
            '\r' if !quoted => continue,
            _ => {}
        }
        if let Some(field) = fields.last_mut() {
            field.push(c);
        }
    }
    fields
}

/// The first line of a list; `None` when a column is missing.
pub fn header(line: &str) -> Option<Columns> {
    let names = fields(line.trim_start_matches('\u{feff}'));
    let column = |name: &str| names.iter().position(|field| field.trim() == name);
    Some(Columns {
        headword: column("headword")?,
        pos: column("pos")?,
        level: column("CEFR")?,
    })
}

/// One row: an entry with its level for every spelling.
pub fn parse_row(columns: Columns, line: &str) -> Line {
    if line.trim().is_empty() {
        return Line::Ignored;
    }
    let row = fields(line);
    let field = |index: usize| row.get(index).map(|field| field.trim());
    let (Some(headword), Some(pos), Some(level)) = (
        field(columns.headword),
        field(columns.pos),
        field(columns.level),
    ) else {
        return Line::Skipped;
    };
    let Some(level) = LEVELS.into_iter().find(|known| *known == level) else {
        return Line::Skipped;
    };
    let Some(pos) = part_of_speech(&pos.to_lowercase()) else {
        return Line::Ignored;
    };
    let entries: Vec<Entry> = headword
        .split('/')
        .map(str::trim)
        .filter(|word| !word.is_empty() && word.chars().count() <= MAX_WORD_CHARS)
        .map(|word| Entry {
            cefr: Some(level),
            ..Entry::bare(word, pos)
        })
        .collect();
    if entries.is_empty() {
        return Line::Skipped;
    }
    Line::Found {
        entries,
        links: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::Entry;

    fn level(headword: &str, pos: &'static str, cefr: &'static str) -> Entry {
        Entry {
            cefr: Some(cefr),
            ..Entry::bare(headword, pos)
        }
    }

    #[test]
    fn f07_r02_cefr_rows_give_a_level_to_every_spelling() {
        let columns = header("\u{feff}headword,pos,CEFR,CoreInventory 1").unwrap();
        assert_eq!(
            parse_row(columns, "analyse/analyze,verb,B1,\"one, two\""),
            Line::Found {
                entries: vec![
                    level("analyse", "verb", "B1"),
                    level("analyze", "verb", "B1")
                ],
                links: Vec::new(),
            }
        );
        assert_eq!(
            parse_row(columns, "\"a \"\"b\"\"\",adjective,C2,"),
            Line::Found {
                entries: vec![level("a \"b\"", "adjective", "C2")],
                links: Vec::new(),
            }
        );
        assert_eq!(parse_row(columns, ""), Line::Ignored);
        for row in ["only,two", "word,noun,Z9,", ",noun,A1,"] {
            assert_eq!(parse_row(columns, row), Line::Skipped, "{row}");
        }
        assert_eq!(header("word,part,level"), None);
    }
}
