//! A sheet as an A4 PDF file. The font travels inside the file, so Vietnamese reads the same
//! everywhere.

use krilla::Document;
use krilla::geom::Point;
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::text::{Font, TextDirection};

use super::{Sheet, Table};

const FONT: &[u8] = include_bytes!("../../assets/fonts/Roboto-Regular.ttf");
/// A4 in points.
const WIDTH: f32 = 595.0;
const HEIGHT: f32 = 842.0;
const MARGIN: f32 = 40.0;
const LINE_HEIGHT: f32 = 16.0;
const TITLE_SIZE: f32 = 16.0;
const TEXT_SIZE: f32 = 9.0;
/// A column is at least this many characters wide.
const MIN_COLUMN: usize = 4;
/// Characters left free between two columns.
const COLUMN_GAP: usize = 2;
pub const LINES_PER_PAGE: usize = 47;

/// One printed line of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line<'a> {
    Title(&'a str),
    Cells { table: usize, cells: &'a [String] },
    Gap,
}

/// The lines of each page. A table that goes on to another page has its header there again.
pub fn paginate(sheet: &Sheet) -> Vec<Vec<Line<'_>>> {
    let mut pages = Vec::new();
    let mut page = vec![Line::Title(&sheet.title)];
    for (index, table) in sheet.tables.iter().enumerate() {
        let header = Line::Cells {
            table: index,
            cells: &table.header,
        };
        // A header alone at the foot of a page reads as an empty table.
        if page.len() + 3 > LINES_PER_PAGE {
            pages.push(std::mem::take(&mut page));
        } else {
            page.push(Line::Gap);
        }
        page.push(header.clone());
        for row in &table.rows {
            if page.len() >= LINES_PER_PAGE {
                pages.push(std::mem::replace(&mut page, vec![header.clone()]));
            }
            page.push(Line::Cells {
                table: index,
                cells: row,
            });
        }
    }
    pages.push(page);
    pages
}

/// Where each column starts: the page is shared by the longest text of every column.
fn columns(table: &Table) -> Vec<f32> {
    let longest: Vec<usize> = (0..table.header.len())
        .map(|column| {
            std::iter::once(&table.header)
                .chain(&table.rows)
                .filter_map(|row| row.get(column))
                .map(|cell| cell.chars().count())
                .fold(MIN_COLUMN, usize::max)
                + COLUMN_GAP
        })
        .collect();
    let all: usize = longest.iter().sum();
    let mut start = MARGIN;
    longest
        .iter()
        .map(|length| {
            let found = start;
            start += (WIDTH - 2.0 * MARGIN) * share(*length, all);
            found
        })
        .collect()
}

fn share(part: usize, all: usize) -> f32 {
    let number = |value: usize| f32::from(u16::try_from(value).unwrap_or(u16::MAX));
    number(part) / number(all.max(1))
}

/// `None` when the file cannot be built.
pub fn render(sheet: &Sheet) -> Option<Vec<u8>> {
    let font = Font::new(FONT.to_vec().into(), 0)?;
    let layout: Vec<Vec<f32>> = sheet.tables.iter().map(columns).collect();
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(sheet.title.clone()));
    for lines in paginate(sheet) {
        let mut page = document.start_page_with(PageSettings::from_wh(WIDTH, HEIGHT)?);
        let mut surface = page.surface();
        let mut y = MARGIN;
        let mut write = |x: f32, y: f32, size: f32, text: &str| {
            surface.draw_text(
                Point::from_xy(x, y),
                font.clone(),
                size,
                text,
                false,
                TextDirection::Auto,
            );
        };
        for line in lines {
            y += LINE_HEIGHT;
            match line {
                Line::Title(title) => write(MARGIN, y, TITLE_SIZE, title),
                Line::Cells { table, cells } => {
                    for (x, cell) in layout.get(table)?.iter().zip(cells) {
                        write(*x, y, TEXT_SIZE, cell);
                    }
                }
                Line::Gap => {}
            }
        }
        surface.finish();
        page.finish();
    }
    document.finish().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Table, word};

    fn sheet(rows: usize) -> Sheet {
        Sheet {
            title: "Error log".to_owned(),
            tables: vec![Table {
                header: vec!["Date".to_owned(), "Count".to_owned()],
                rows: (0..rows)
                    .map(|n| vec![format!("day {n}"), "1".to_owned()])
                    .collect(),
            }],
        }
    }

    #[test]
    fn f12_r02_pdf_columns_do_not_touch() {
        // The average width of a character of the font at this size, measured on a page.
        const CHARACTER: f32 = 4.7;
        for locale in ["vi", "en"] {
            let header: Vec<String> = [
                "date", "mode", "correct", "total", "band", "counted", "excluded",
            ]
            .iter()
            .map(|key| word(locale, key))
            .collect();
            let mut row = vec![String::new(); header.len()];
            row[0] = "2027-03-09".to_owned();
            row[6] = word(locale, "excluded.not_newest");
            let table = Table {
                header,
                rows: vec![row],
            };
            let starts = columns(&table);
            for (index, pair) in starts.windows(2).enumerate() {
                let longest = table.header[index].chars().count();
                let text = f32::from(u16::try_from(longest).unwrap()) * CHARACTER;
                assert!(
                    pair[1] - pair[0] >= text + 2.0,
                    "{locale}: {}",
                    table.header[index]
                );
            }
        }
    }

    #[test]
    fn f12_r02_pdf_pages_repeat_the_header() {
        let long = sheet(120);
        let pages = paginate(&long);
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[0][0], Line::Title("Error log"));
        for page in &pages {
            assert!(page.len() <= LINES_PER_PAGE);
            let header = page.iter().find_map(|line| match line {
                Line::Cells { cells, .. } => Some(cells[0].as_str()),
                _ => None,
            });
            assert_eq!(header, Some("Date"));
        }
        let printed = pages
            .iter()
            .flatten()
            .filter(|line| matches!(line, Line::Cells { cells, .. } if cells[0] != "Date"))
            .count();
        assert_eq!(printed, 120);
        assert_eq!(paginate(&sheet(0)).len(), 1);
    }
}
