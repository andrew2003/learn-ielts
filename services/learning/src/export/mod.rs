//! The files a learner downloads (F12-R02, F09-R04): titled tables as CSV or PDF, in the
//! language of their profile.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub mod pdf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub title: String,
    pub tables: Vec<Table>,
}

const VI: &str = include_str!("locales/vi.json");
const EN: &str = include_str!("locales/en.json");

type Words = BTreeMap<String, String>;

/// Vietnamese unless the profile says English.
fn words(locale: &str) -> &'static Words {
    static VIETNAMESE: LazyLock<Words> = LazyLock::new(|| read(VI));
    static ENGLISH: LazyLock<Words> = LazyLock::new(|| read(EN));
    if locale == "en" {
        &ENGLISH
    } else {
        &VIETNAMESE
    }
}

/// The files are part of the program; a test reads both.
fn read(text: &str) -> Words {
    serde_json::from_str(text).unwrap_or_default()
}

/// The words of one language. A missing key shows as itself.
pub fn word(locale: &str, key: &str) -> String {
    words(locale)
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// The name of a code of the group (`cause`, `code`, ...). A code without a name shows as itself.
pub fn name(locale: &str, group: &str, code: &str) -> String {
    words(locale)
        .get(&format!("{group}.{code}"))
        .cloned()
        .unwrap_or_else(|| code.to_owned())
}

/// A spreadsheet runs a cell that starts like a formula; a quote in front keeps it as text.
fn as_text(cell: &str) -> Cow<'_, str> {
    if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        Cow::Owned(format!("'{cell}"))
    } else {
        Cow::Borrowed(cell)
    }
}

/// UTF-8 with a byte order mark and CRLF, so that a spreadsheet reads Vietnamese. The title is
/// left out; an empty line separates the tables.
pub fn csv(sheet: &Sheet) -> Option<Vec<u8>> {
    let mut file = "\u{feff}".as_bytes().to_vec();
    for (index, table) in sheet.tables.iter().enumerate() {
        if index > 0 {
            file.extend_from_slice(b"\r\n");
        }
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut file);
        for record in std::iter::once(&table.header).chain(&table.rows) {
            writer
                .write_record(record.iter().map(|cell| as_text(cell).into_owned()))
                .ok()?;
        }
        writer.flush().ok()?;
    }
    Some(file)
}

#[cfg(test)]
mod tests {
    use common::taxonomy::{Cause, QuestionType, Skill};

    use super::*;

    fn cells(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn f12_r02_csv_escapes_a_formula_cell() {
        let sheet = Sheet {
            title: "not printed".to_owned(),
            tables: vec![
                Table {
                    header: cells(&["Ngày", "Ghi"]),
                    rows: vec![cells(&["=1+1", "+a"]), cells(&["-2", "@x"])],
                },
                Table {
                    header: cells(&["a,b"]),
                    rows: vec![cells(&["\tq"]), cells(&["\rr"]), cells(&["a=b"])],
                },
            ],
        };

        let text = String::from_utf8(csv(&sheet).unwrap()).unwrap();

        assert_eq!(
            text,
            "\u{feff}Ngày,Ghi\r\n'=1+1,'+a\r\n'-2,'@x\r\n\r\n\"a,b\"\r\n'\tq\r\n\"'\rr\"\r\na=b\r\n"
        );
    }

    #[test]
    fn f12_r02_both_languages_have_the_same_words() {
        assert_eq!(word("vi", "date"), "Ngày");
        assert_eq!(word("en", "date"), "Date");
        assert_eq!(word("fr", "date"), "Ngày", "Vietnamese is the default");
        let keys = |locale: &str| -> Vec<String> { words(locale).keys().cloned().collect() };
        assert_eq!(keys("vi"), keys("en"));
    }

    #[test]
    fn f09_r04_every_cause_and_listening_type_has_a_name() {
        let types = QuestionType::for_skill(Skill::Listening)
            .map(|kind| ("code", kind.as_str().to_ascii_uppercase()));
        let causes = Cause::ALL
            .iter()
            .map(|cause| ("cause", cause.as_str().to_owned()));
        for (group, code) in types.chain(causes) {
            for locale in ["vi", "en"] {
                let found = name(locale, group, &code);
                assert_ne!(found, code, "{locale} {group}");
                assert!(
                    found.starts_with(char::is_uppercase),
                    "{locale} {group}: {found}"
                );
            }
        }
        assert_eq!(name("en", "code", "TABLE_COMPLETION"), "Table completion");
        assert_eq!(name("en", "cause", "NEEDS_CHECK"), "Needs a check");
        for (group, code) in [("code", "ART-01"), ("cause", "SOMETHING_NEW")] {
            assert_eq!(name("vi", group, code), code, "no name: the code itself");
        }
    }
}
