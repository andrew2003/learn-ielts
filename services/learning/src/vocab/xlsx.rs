//! The first two columns of the first sheet of an `.xlsx` file. The file is from outside: its
//! unpacked size is measured before anything is parsed, and cells are read one at a time, so a
//! far-off cell reserves nothing.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, sink};

use calamine::{DataRef, Reader, Xlsx};

use super::card::MAX_MEANING_CHARS;
use super::import::{ImportError, MAX_ROWS, RawRow, push};

/// What all parts of the file may unpack to.
const MAX_UNPACKED_BYTES: u64 = 20 * 1024 * 1024;
/// One more than the longest text a row may have, so that a longer one is still reported.
const MAX_CELL_CHARS: usize = MAX_MEANING_CHARS + 1;

/// Unpacks every part to nowhere and counts: the sizes written in the file are not trusted.
fn check_size(bytes: &[u8]) -> Result<(), ImportError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| ImportError::BadFile)?;
    let mut left = MAX_UNPACKED_BYTES;
    for index in 0..archive.len() {
        let part = archive.by_index(index).map_err(|_| ImportError::BadFile)?;
        let read = std::io::copy(&mut part.take(left + 1), &mut sink())
            .map_err(|_| ImportError::BadFile)?;
        left = left.checked_sub(read).ok_or(ImportError::BadFile)?;
    }
    Ok(())
}

fn text_of(value: &DataRef<'_>) -> Option<String> {
    let cut = |text: &str| text.chars().take(MAX_CELL_CHARS).collect::<String>();
    let text = match value {
        DataRef::String(text) => cut(text),
        DataRef::SharedString(text) => cut(text),
        DataRef::Int(number) => number.to_string(),
        DataRef::Float(number) => number.to_string(),
        DataRef::Bool(truth) => truth.to_string(),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some(text)
}

/// Column A is the word, column B the meaning.
pub fn rows(bytes: &[u8]) -> Result<Vec<RawRow>, ImportError> {
    check_size(bytes)?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(|_| ImportError::BadFile)?;
    let sheet = book
        .sheet_names()
        .into_iter()
        .next()
        .ok_or(ImportError::BadFile)?;
    let mut cells = book
        .worksheet_cells_reader(&sheet)
        .map_err(|_| ImportError::BadFile)?;
    let mut found: BTreeMap<u32, RawRow> = BTreeMap::new();
    while let Some(cell) = cells.next_cell().map_err(|_| ImportError::BadFile)? {
        let (row, column) = cell.get_position();
        if column > 1 {
            continue;
        }
        let Some(text) = text_of(cell.get_value()) else {
            continue;
        };
        let line = found.entry(row).or_default();
        if column == 0 {
            line.word = text;
        } else {
            line.meaning = text;
        }
        // The header and one row too many.
        if found.len() > MAX_ROWS + 1 {
            return Err(ImportError::TooManyRows);
        }
    }
    let mut rows = Vec::new();
    for row in found.into_values() {
        push(&mut rows, row)?;
    }
    if rows.is_empty() {
        return Err(ImportError::BadFile);
    }
    Ok(rows)
}
