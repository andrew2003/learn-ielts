//! Rules of the vocabulary cards: what makes two entries the same word or meaning, and the
//! names of the memories, ratings and games. Pure: no database, no clock.

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

pub mod schedule;

/// A word as it is compared: NFC, trimmed, inner spaces collapsed, lower case.
pub fn headword_key(text: &str) -> String {
    let composed: String = text.nfc().collect();
    composed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Which meaning of a word a card holds: the dictionary sense it was picked from, else the text
/// of the meaning.
pub fn meaning_key(
    sense_id: Option<Uuid>,
    pos: Option<&str>,
    meaning_en: Option<&str>,
    meaning_vi: Option<&str>,
) -> String {
    if let Some(sense_id) = sense_id {
        return format!("sense:{sense_id}");
    }
    let text = [pos, meaning_en, meaning_vi]
        .map(|part| headword_key(part.unwrap_or_default()))
        .join("|");
    let hash: String = Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("text:{hash}")
}

/// One of the three memories of a card. `read` and `listen` are on for every card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Memory {
    Read,
    Listen,
    Use,
}

/// How well the learner remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    Again,
    Hard,
    Good,
    Easy,
}

/// What the review was done with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Flashcard,
    CatchSound,
    TypeByEar,
    SynonymPairs,
    PatchSentence,
    CollocationMatch,
}

macro_rules! names {
    ($type:ident { $($variant:ident => $name:literal),+ $(,)? }) => {
        impl $type {
            /// The name in the contract and in the database.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

pub mod card;
pub mod collocation;
pub mod games;
pub mod import;
pub mod listed;
pub mod progress;
pub mod queue;
pub mod xlsx;

names!(Memory { Read => "read", Listen => "listen", Use => "use" });
names!(Rating { Again => "again", Hard => "hard", Good => "good", Easy => "easy" });
names!(Game {
    Flashcard => "flashcard",
    CatchSound => "catch_sound",
    TypeByEar => "type_by_ear",
    SynonymPairs => "synonym_pairs",
    PatchSentence => "patch_sentence",
    CollocationMatch => "collocation_match",
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f07_r01_the_key_of_a_word_ignores_case_spaces_and_composition() {
        assert_eq!(headword_key("  Car \t  Park "), "car park");
        assert_eq!(headword_key("CAFE\u{301}"), "caf\u{e9}");
        assert_eq!(headword_key("caf\u{e9}"), headword_key("cafe\u{301}"));
    }

    #[test]
    fn f07_r01_the_key_of_a_meaning_is_the_sense_or_the_text() {
        let sense = Uuid::from_u128(7);
        assert_eq!(
            meaning_key(Some(sense), Some("noun"), Some("a"), None),
            format!("sense:{sense}")
        );
        let text = meaning_key(None, Some("noun"), Some("A  Small animal"), None);
        assert!(text.starts_with("text:"));
        assert_eq!(text.len(), "text:".len() + 64);
        assert_eq!(
            text,
            meaning_key(None, Some("Noun"), Some(" a small animal "), None)
        );
        assert_ne!(
            text,
            meaning_key(None, Some("verb"), Some("a small animal"), None)
        );
        // The same words in another field are another meaning.
        assert_ne!(
            text,
            meaning_key(None, Some("noun"), None, Some("a small animal"))
        );
    }
}
