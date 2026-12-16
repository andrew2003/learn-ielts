//! The open dictionaries: what one line of each source file holds. Pure: no database, no files.
//! The files are data from outside: they are parsed, never obeyed, and never logged.

use sha2::{Digest, Sha256};
use uuid::Uuid;

pub mod arpabet;
pub mod cefr;
pub mod lookup;
pub mod vietnamese;
pub mod wiktionary;

/// The longest headword that is stored, as long as a card may hold.
pub const MAX_WORD_CHARS: usize = 100;
/// A meaning or an example is cut to this.
pub const MAX_TEXT_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    EnWiktionary,
    ViWiktionary,
    CmuDict,
    CefrJ,
    Octanove,
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::EnWiktionary,
        Self::ViWiktionary,
        Self::CmuDict,
        Self::CefrJ,
        Self::Octanove,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::EnWiktionary => "enwiktionary",
            Self::ViWiktionary => "viwiktionary",
            Self::CmuDict => "cmudict",
            Self::CefrJ => "cefr-j",
            Self::Octanove => "octanove",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sense {
    pub id: Uuid,
    pub meaning_en: Option<String>,
    pub meaning_vi: Option<String>,
    pub examples: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub headword: String,
    pub pos: &'static str,
    pub ipa_uk: Option<String>,
    pub ipa_us: Option<String>,
    pub word_family: Vec<String>,
    pub cefr: Option<&'static str>,
    pub senses: Vec<Sense>,
}

impl Entry {
    /// An entry that says nothing yet about its word.
    pub fn bare(headword: &str, pos: &'static str) -> Self {
        Self {
            headword: headword.to_owned(),
            pos,
            ipa_uk: None,
            ipa_us: None,
            word_family: Vec::new(),
            cefr: None,
            senses: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// An inflected form and its lemma: `studies` and `study`.
    Form,
    /// Another spelling and the usual one: `analyse` and `analyze`.
    Alt,
}

impl LinkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Form => "form",
            Self::Alt => "alt",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Form, Self::Alt]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub from_key: String,
    pub to_key: String,
    pub kind: LinkKind,
}

/// What one line of a source file gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    Found {
        entries: Vec<Entry>,
        links: Vec<Link>,
    },
    /// Nothing for this app: a comment, another language, a proper name.
    Ignored,
    /// A line that cannot be read; it is counted.
    Skipped,
}

/// The part of speech of the app for a tag of a source; `None` for a proper name, which is not
/// kept.
pub fn part_of_speech(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "name" => return None,
        "noun" => "noun",
        // "vern" is a typo in the CEFR-J list.
        "verb" | "be-verb" | "do-verb" | "have-verb" | "modal auxiliary" | "vern" => "verb",
        "adj" | "adjective" => "adjective",
        "adv" | "adverb" => "adverb",
        "prep" | "preposition" => "preposition",
        "conj" | "conjunction" => "conjunction",
        "pron" | "pronoun" => "pronoun",
        "det" | "article" | "determiner" => "determiner",
        "intj" | "interjection" => "interjection",
        "phrase" | "prep_phrase" | "proverb" => "phrase",
        _ => "other",
    })
}

/// The id of a sense, the same whenever the same source is imported again.
pub fn sense_id(source: Source, headword_key: &str, pos: &str, gloss: &str) -> Uuid {
    let digest = Sha256::digest(format!(
        "{}\0{headword_key}\0{pos}\0{gloss}",
        source.as_str()
    ));
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// At most `MAX_TEXT_CHARS` characters.
pub fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f07_r02_parts_of_speech_are_the_ones_of_the_app() {
        for (tag, pos) in [
            ("noun", "noun"),
            ("verb", "verb"),
            ("be-verb", "verb"),
            ("modal auxiliary", "verb"),
            ("adj", "adjective"),
            ("adjective", "adjective"),
            ("adv", "adverb"),
            ("prep", "preposition"),
            ("conj", "conjunction"),
            ("pron", "pronoun"),
            ("det", "determiner"),
            ("article", "determiner"),
            ("intj", "interjection"),
            ("phrase", "phrase"),
            ("prep_phrase", "phrase"),
            ("proverb", "phrase"),
            ("num", "other"),
            ("something new", "other"),
        ] {
            assert_eq!(part_of_speech(tag), Some(pos), "{tag}");
        }
        assert_eq!(part_of_speech("name"), None);
    }

    #[test]
    fn f07_r02_a_sense_id_depends_on_the_source_word_part_and_text() {
        let id = sense_id(Source::EnWiktionary, "record", "noun", "a written account");
        assert_eq!(
            id,
            sense_id(Source::EnWiktionary, "record", "noun", "a written account")
        );
        for other in [
            sense_id(Source::ViWiktionary, "record", "noun", "a written account"),
            sense_id(Source::EnWiktionary, "records", "noun", "a written account"),
            sense_id(Source::EnWiktionary, "record", "verb", "a written account"),
            sense_id(Source::EnWiktionary, "record", "noun", "another"),
        ] {
            assert_ne!(id, other);
        }
    }

    #[test]
    fn f07_r02_long_text_is_cut_at_a_character() {
        let long = "\u{e9}".repeat(MAX_TEXT_CHARS + 20);
        assert_eq!(cut(&long).chars().count(), MAX_TEXT_CHARS);
        assert_eq!(cut("short"), "short");
    }
}
