//! Loads the reference list that suggested phrases are checked against (F07-R17): the DANTE
//! download (Lexical Computing, CC BY 4.0). Expressions are kept word for word, a headword and
//! its partners as pairs. An import replaces every row of the source, in one transaction.

use std::collections::BTreeMap;
use std::io::BufRead;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use sqlx::PgPool;

use crate::store::StoreError;
use crate::store::suggestions;
use crate::vocab::listed::{WORDS, key_words};

pub const SOURCE: &str = "dante";
pub const LICENCE: &str = "CC BY 4.0";
/// What a screen shows under phrases checked against the list.
pub const ATTRIBUTION: &str = "DANTE (Lexical Computing), CC BY 4.0";

const EXPRESSIONS: [&str; 5] = ["PHR", "CPD", "CHUNK", "PHRV", "VAR"];
const PARTNERS: [&str; 3] = ["COLLOC", "SUPPREP", "STRSTAT"];

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("the file is not readable XML: nothing changed")]
    Broken,
    #[error("the file has no phrase of this source: nothing changed")]
    NoPhrase,
    #[error("{0}")]
    Store(#[from] StoreError),
}

/// Each key once, with whether its two words may come either way round.
pub type Keys = BTreeMap<String, bool>;

/// What the text being read is.
#[derive(Clone, Copy)]
enum Part {
    Headword,
    Expression,
    Partner,
}

#[derive(Default)]
struct Entry {
    headword: Option<String>,
    expressions: Vec<String>,
    partners: Vec<String>,
}

impl Entry {
    fn add(&mut self, part: Part, text: String) {
        match part {
            Part::Headword => {
                self.headword.get_or_insert(text);
            }
            Part::Expression => self.expressions.push(text),
            Part::Partner => self.partners.push(text),
        }
    }

    fn keys_into(self, keys: &mut Keys) {
        for expression in &self.expressions {
            let words = key_words(expression);
            if WORDS.contains(&words.len()) {
                keys.entry(words.join(" ")).or_insert(false);
            }
        }
        let head = key_words(self.headword.as_deref().unwrap_or_default());
        let [head] = head.as_slice() else {
            return;
        };
        for partner in &self.partners {
            if let [partner] = key_words(partner).as_slice() {
                let mut pair = [head.as_str(), partner.as_str()];
                pair.sort_unstable();
                keys.insert(pair.join(" "), true);
            }
        }
    }
}

/// A support verb of the headword is the `label` of a `SUPPV` element.
fn add_support_verb(
    entry: &mut Option<Entry>,
    element: &BytesStart<'_>,
) -> Result<(), SourceError> {
    let Some(entry) = entry.as_mut() else {
        return Ok(());
    };
    if element.local_name().as_ref() != "SUPPV" {
        return Ok(());
    }
    let found = element
        .try_get_attribute("label")
        .map_err(|_| SourceError::Broken)?;
    let Some(attribute) = found else {
        return Ok(());
    };
    let label = attribute
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(|_| SourceError::Broken)?;
    entry.add(Part::Partner, label.into_owned());
    Ok(())
}

/// Reads the whole download, one entry at a time.
pub fn read_keys(input: impl BufRead) -> Result<Keys, SourceError> {
    let mut reader = Reader::from_reader(input);
    let mut keys = Keys::new();
    let mut entry: Option<Entry> = None;
    // The text of an element is what comes before its first child.
    let mut open: Option<(Part, String)> = None;
    let mut depth = 0_usize;
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|_| SourceError::Broken)?;
        // Whatever starts or ends, the text read so far is complete.
        if matches!(event, Event::Start(_) | Event::Empty(_) | Event::End(_))
            && let (Some((part, text)), Some(entry)) = (open.take(), entry.as_mut())
        {
            entry.add(part, text);
        }
        match event {
            Event::Start(element) => {
                depth += 1;
                let name = element.local_name();
                let name = name.as_ref();
                if name == "Entry" {
                    entry = Some(Entry::default());
                } else if name == "HWD" {
                    open = Some((Part::Headword, String::new()));
                } else if EXPRESSIONS.contains(&name) {
                    open = Some((Part::Expression, String::new()));
                } else if PARTNERS.contains(&name) {
                    open = Some((Part::Partner, String::new()));
                } else {
                    add_support_verb(&mut entry, &element)?;
                }
            }
            Event::Empty(element) => add_support_verb(&mut entry, &element)?,
            Event::End(element) => {
                depth = depth.checked_sub(1).ok_or(SourceError::Broken)?;
                if element.local_name().as_ref() == "Entry"
                    && let Some(done) = entry.take()
                {
                    done.keys_into(&mut keys);
                }
            }
            Event::Text(text) => {
                if let Some((_, open)) = open.as_mut() {
                    open.push_str(&text.xml10_content());
                }
            }
            Event::CData(text) => {
                if let Some((_, open)) = open.as_mut() {
                    open.push_str(&text.xml10_content());
                }
            }
            Event::GeneralRef(reference) => {
                if let Some((_, open)) = open.as_mut() {
                    let character = reference
                        .resolve_char_ref()
                        .map_err(|_| SourceError::Broken)?;
                    match character {
                        Some(character) => open.push(character),
                        None => open.push_str(
                            quick_xml::escape::resolve_predefined_entity(&reference).unwrap_or(" "),
                        ),
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    // A file cut short leaves elements open.
    if depth != 0 {
        return Err(SourceError::Broken);
    }
    Ok(keys)
}

/// Replaces the list with what `input` holds; nothing changes when it cannot be read whole or
/// has no phrase. Returns how many phrases are kept.
pub async fn import(pool: &PgPool, input: impl BufRead) -> Result<usize, SourceError> {
    let keys = read_keys(input)?;
    if keys.is_empty() {
        return Err(SourceError::NoPhrase);
    }
    suggestions::replace_source(pool, SOURCE, LICENCE, &keys).await?;
    Ok(keys.len())
}
