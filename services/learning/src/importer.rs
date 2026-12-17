//! Loading one dictionary file: the lines are read one by one, and the whole source is replaced
//! in one transaction. Only counts are reported, never text of a file.

use std::io::{self, BufRead};

use common::events::IdGenerator;
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::dictionary::{Entry, Line, Link, Source, arpabet, cefr, vietnamese, wiktionary};
use crate::store::{StoreError, dictionary};
use crate::vocab::headword_key;

/// A longer line is skipped without being held.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
/// Entries and links held before they are written.
const BATCH_SIZE: usize = 500;

pub const USAGE: &str = "usage: learning-dictionary import --source \
    <enwiktionary|viwiktionary|cmudict|cefr-j|octanove> <file|->\n\
    or: learning-dictionary decks\n    or: learning-dictionary collocation-source <dante.xml>";

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub source: Source,
    /// A path, or `-` for standard input.
    pub input: String,
}

pub fn parse_args(args: &[String]) -> Option<Command> {
    let [verb, flag, source, input] = args else {
        return None;
    };
    if verb != "import" || flag != "--source" {
        return None;
    }
    Some(Command {
        source: Source::parse(source)?,
        input: input.clone(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub entries: u64,
    pub skipped: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("the file has no entry of this source ({skipped} lines skipped): nothing changed")]
    NoEntry { skipped: u64 },
    #[error("cannot read the file: {0}")]
    Read(#[from] io::Error),
    #[error("{0}")]
    Store(#[from] StoreError),
}

/// Replaces everything of `source` with the content of `reader`. A source is replaced in one
/// transaction: readers see the old data until the end, and a file with no entry changes nothing.
pub async fn import(
    pool: &PgPool,
    source: Source,
    mut reader: impl BufRead,
    now: OffsetDateTime,
    ids: &dyn IdGenerator,
) -> Result<Summary, ImportError> {
    let mut tx = pool.begin().await.map_err(StoreError::from)?;
    dictionary::clear(&mut tx, source).await?;

    let mut summary = Summary {
        entries: 0,
        skipped: 0,
    };
    let mut entries: Vec<(Uuid, Entry)> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let mut columns = None;
    let mut buffer = Vec::new();
    loop {
        let text = match read_line(&mut reader, &mut buffer)? {
            Read::End => break,
            Read::TooLong => None,
            // The database takes no NUL character, neither raw nor escaped in JSON.
            Read::Line => std::str::from_utf8(&buffer)
                .ok()
                .filter(|text| !text.contains('\0') && !text.contains("\\u0000")),
        };
        let Some(text) = text else {
            summary.skipped += 1;
            continue;
        };
        let line = match source {
            Source::EnWiktionary | Source::ViWiktionary => wiktionary::parse_line(source, text),
            Source::CmuDict => arpabet::parse_line(text),
            Source::CefrJ | Source::Octanove => match columns {
                Some(columns) => cefr::parse_row(columns, text),
                // The first line names the columns; a file without them is another file.
                None => {
                    columns = cefr::header(text);
                    if columns.is_none() {
                        break;
                    }
                    Line::Ignored
                }
            },
        };
        match line {
            Line::Found {
                entries: found,
                links: found_links,
            } => {
                summary.entries += found.len() as u64;
                entries.extend(found.into_iter().map(|entry| (ids.next_id(), entry)));
                links.extend(found_links);
            }
            Line::Ignored => {}
            Line::Skipped => summary.skipped += 1,
        }
        if entries.len() + links.len() >= BATCH_SIZE {
            write(&mut tx, source, &mut entries, &mut links).await?;
        }
    }
    if summary.entries == 0 {
        tx.rollback().await.map_err(StoreError::from)?;
        return Err(ImportError::NoEntry {
            skipped: summary.skipped,
        });
    }
    write(&mut tx, source, &mut entries, &mut links).await?;
    dictionary::finish(&mut tx, source, now, summary.entries, summary.skipped).await?;
    tx.commit().await.map_err(StoreError::from)?;
    Ok(summary)
}

/// Writes the held batch, with the Vietnamese words of its meanings, and empties it.
async fn write(
    tx: &mut Transaction<'_, Postgres>,
    source: Source,
    entries: &mut Vec<(Uuid, Entry)>,
    links: &mut Vec<Link>,
) -> Result<(), StoreError> {
    let terms: Vec<dictionary::ViTerm> = entries
        .iter()
        .flat_map(|(_, entry)| {
            let english_key = headword_key(&entry.headword);
            entry
                .senses
                .iter()
                .filter_map(|sense| sense.meaning_vi.as_deref())
                .flat_map(vietnamese::terms)
                .map(move |vi_key| dictionary::ViTerm {
                    vi_plain: vietnamese::plain(&vi_key),
                    vi_key,
                    english_key: english_key.clone(),
                })
        })
        .collect();
    dictionary::add(tx, source, entries, links, &terms).await?;
    entries.clear();
    links.clear();
    Ok(())
}

enum Read {
    Line,
    TooLong,
    End,
}

/// The next line into `buffer`, without its end. Never holds more than `MAX_LINE_BYTES`.
fn read_line(reader: &mut impl BufRead, buffer: &mut Vec<u8>) -> io::Result<Read> {
    buffer.clear();
    let mut too_long = false;
    let mut read = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        read = true;
        let end = chunk.iter().position(|byte| *byte == b'\n');
        let part = &chunk[..end.unwrap_or(chunk.len())];
        if buffer.len() + part.len() > MAX_LINE_BYTES {
            too_long = true;
            buffer.clear();
        }
        if !too_long {
            buffer.extend_from_slice(part);
        }
        let used = end.map_or(chunk.len(), |end| end + 1);
        reader.consume(used);
        if end.is_some() {
            break;
        }
    }
    Ok(match (read, too_long) {
        (false, _) => Read::End,
        (true, true) => Read::TooLong,
        (true, false) => Read::Line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<(Source, String)> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse_args(&args).map(|command| (command.source, command.input))
    }

    #[test]
    fn f07_r02_the_import_command_names_a_source_and_a_file() {
        for source in Source::ALL {
            assert_eq!(
                parse(&["import", "--source", source.as_str(), "some/file"]),
                Some((source, "some/file".to_owned()))
            );
        }
        assert_eq!(
            parse(&["import", "--source", "cmudict", "-"]),
            Some((Source::CmuDict, "-".to_owned()))
        );
        for args in [
            &[][..],
            &["import"],
            &["import", "--source", "cmudict"],
            &["import", "--source", "cambridge", "file"],
            &["export", "--source", "cmudict", "file"],
            &["import", "--from", "cmudict", "file"],
            &["import", "--source", "cmudict", "file", "more"],
        ] {
            assert_eq!(parse(args), None, "{args:?}");
        }
    }
}
