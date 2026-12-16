//! The fields of a card: their names, their limits and where each value came from. Pure: no
//! database, no clock. The values are the learner's own text or come from outside: never logged.

use std::collections::BTreeMap;

use common::taxonomy::Topic;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::dictionary::cefr;
use crate::dictionary::lookup::FoundEntry;

pub const MAX_HEADWORD_CHARS: usize = 100;
pub const MAX_MEANING_CHARS: usize = 500;
pub const MAX_NOTE_CHARS: usize = 2000;
pub const MAX_IPA_CHARS: usize = 60;
pub const MAX_LIST_ITEMS: usize = 30;
pub const MAX_ITEM_CHARS: usize = 200;
pub const MAX_SENTENCE_CHARS: usize = 500;
pub const MAX_CONTEXTS: i64 = 50;
/// A memory this stable is in long-term review.
const REVIEW_STABILITY_DAYS: f32 = 7.0;
/// What the search for a word in recordings accepts.
const MAX_SEARCH_CHARS: usize = 60;
const MAX_SEARCH_WORDS: usize = 5;

pub const PARTS_OF_SPEECH: [&str; 11] = [
    "noun",
    "verb",
    "adjective",
    "adverb",
    "preposition",
    "conjunction",
    "pronoun",
    "determiner",
    "interjection",
    "phrase",
    "other",
];

/// A field of a card that can be edited and has a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Pos,
    IpaUk,
    IpaUs,
    MeaningVi,
    MeaningEn,
    WordFamily,
    Paraphrases,
    Collocations,
    Topic,
    Cefr,
    Note,
}

/// Who wrote the value of a field (F07-R07).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    User,
    Original,
    Ai,
}

/// Where a card or a sentence came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Manual,
    Listening,
    Reading,
    Error,
    Deck,
    Import,
}

names!(Field {
    Pos => "pos",
    IpaUk => "ipa_uk",
    IpaUs => "ipa_us",
    MeaningVi => "meaning_vi",
    MeaningEn => "meaning_en",
    WordFamily => "word_family",
    Paraphrases => "paraphrases",
    Collocations => "collocations",
    Topic => "topic",
    Cefr => "cefr",
    Note => "note",
});
names!(Source { User => "user", Original => "original", Ai => "ai" });
names!(Origin {
    Manual => "manual",
    Listening => "listening",
    Reading => "reading",
    Error => "error",
    Deck => "deck",
    Import => "import",
});

impl Field {
    pub const ALL: [Self; 11] = [
        Self::Pos,
        Self::IpaUk,
        Self::IpaUs,
        Self::MeaningVi,
        Self::MeaningEn,
        Self::WordFamily,
        Self::Paraphrases,
        Self::Collocations,
        Self::Topic,
        Self::Cefr,
        Self::Note,
    ];

    /// Whether the background fill may write it: the note belongs to the learner.
    pub fn is_fillable(self) -> bool {
        self != Self::Note
    }

    fn is_list(self) -> bool {
        matches!(
            self,
            Self::WordFamily | Self::Paraphrases | Self::Collocations
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Text(Option<String>),
    List(Vec<String>),
}

impl FieldValue {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Text(text) => text.is_none(),
            Self::List(items) => items.is_empty(),
        }
    }

    /// A value the service itself stored, which may be longer than what an edit may write.
    pub fn stored(field: Field, value: &Value) -> Self {
        if field.is_list() {
            let items = value.as_array().into_iter().flatten();
            Self::List(items.filter_map(Value::as_str).map(str::to_owned).collect())
        } else {
            Self::Text(value.as_str().map(str::to_owned))
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Text(text) => json!(text),
            Self::List(items) => json!(items),
        }
    }
}

/// The editable values of a card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    pub pos: Option<String>,
    pub ipa_uk: Option<String>,
    pub ipa_us: Option<String>,
    pub meaning_vi: Option<String>,
    pub meaning_en: Option<String>,
    pub word_family: Vec<String>,
    pub paraphrases: Vec<String>,
    pub collocations: Vec<String>,
    pub topic: Option<String>,
    pub cefr: Option<String>,
    pub note: Option<String>,
}

impl Content {
    pub fn get(&self, field: Field) -> FieldValue {
        let text = |value: &Option<String>| FieldValue::Text(value.clone());
        let list = |items: &[String]| FieldValue::List(items.to_vec());
        match field {
            Field::Pos => text(&self.pos),
            Field::IpaUk => text(&self.ipa_uk),
            Field::IpaUs => text(&self.ipa_us),
            Field::MeaningVi => text(&self.meaning_vi),
            Field::MeaningEn => text(&self.meaning_en),
            Field::WordFamily => list(&self.word_family),
            Field::Paraphrases => list(&self.paraphrases),
            Field::Collocations => list(&self.collocations),
            Field::Topic => text(&self.topic),
            Field::Cefr => text(&self.cefr),
            Field::Note => text(&self.note),
        }
    }

    /// A value of the wrong kind for the field clears it.
    pub fn set(&mut self, field: Field, value: FieldValue) {
        let (text, list) = match value {
            FieldValue::Text(text) => (text, Vec::new()),
            FieldValue::List(items) => (None, items),
        };
        match field {
            Field::Pos => self.pos = text,
            Field::IpaUk => self.ipa_uk = text,
            Field::IpaUs => self.ipa_us = text,
            Field::MeaningVi => self.meaning_vi = text,
            Field::MeaningEn => self.meaning_en = text,
            Field::WordFamily => self.word_family = list,
            Field::Paraphrases => self.paraphrases = list,
            Field::Collocations => self.collocations = list,
            Field::Topic => self.topic = text,
            Field::Cefr => self.cefr = text,
            Field::Note => self.note = text,
        }
    }
}

/// Trimmed text without control characters; line breaks and tabs stay in long text.
pub fn clean(text: &str, many_lines: bool) -> Option<String> {
    let text = text.trim();
    let allowed = |c: char| !c.is_control() || (many_lines && matches!(c, '\n' | '\r' | '\t'));
    text.chars().all(allowed).then(|| text.to_owned())
}

/// A word to save: 1 to 100 characters, one line.
pub fn headword(text: &str) -> Option<String> {
    clean(text, false).filter(|word| !word.is_empty() && word.chars().count() <= MAX_HEADWORD_CHARS)
}

fn limited(text: &str, many_lines: bool, max: usize) -> Option<String> {
    clean(text, many_lines).filter(|text| text.chars().count() <= max)
}

/// The value of an edit or of the background fill. `None` when it does not fit the field;
/// `null` and blank text clear it.
pub fn parse_value(field: Field, value: &Value) -> Option<FieldValue> {
    if field.is_list() {
        return match value {
            Value::Null => Some(FieldValue::List(Vec::new())),
            Value::Array(items) if items.len() <= MAX_LIST_ITEMS => items
                .iter()
                .map(|item| {
                    limited(item.as_str()?, false, MAX_ITEM_CHARS).filter(|item| !item.is_empty())
                })
                .collect::<Option<Vec<_>>>()
                .map(FieldValue::List),
            _ => None,
        };
    }
    let text = match value {
        Value::Null => return Some(FieldValue::Text(None)),
        Value::String(text) => text,
        _ => return None,
    };
    let text = match field {
        Field::Note => limited(text, true, MAX_NOTE_CHARS)?,
        Field::MeaningVi | Field::MeaningEn => limited(text, true, MAX_MEANING_CHARS)?,
        Field::IpaUk | Field::IpaUs => limited(text, false, MAX_IPA_CHARS)?,
        _ => clean(text, false)?,
    };
    if text.is_empty() {
        return Some(FieldValue::Text(None));
    }
    let known = match field {
        Field::Pos => PARTS_OF_SPEECH.contains(&text.as_str()),
        Field::Topic => Topic::parse(&text).is_some(),
        Field::Cefr => cefr::LEVELS.contains(&text.as_str()),
        _ => true,
    };
    known.then_some(FieldValue::Text(Some(text)))
}

/// The fields the background fill is asked for: empty ones the learner never wrote.
pub fn wanted(content: &Content, sources: &BTreeMap<Field, Source>) -> Vec<Field> {
    Field::ALL
        .into_iter()
        .filter(|field| {
            field.is_fillable()
                && content.get(*field).is_empty()
                && sources.get(field) != Some(&Source::User)
        })
        .collect()
}

/// How far a card is, from the `(reps, stability, enabled)` of its memories.
pub fn stage(memories: &[(i32, Option<f32>, bool)]) -> &'static str {
    if memories.iter().all(|(reps, _, _)| *reps == 0) {
        return "new";
    }
    let settled = memories
        .iter()
        .filter(|(_, _, enabled)| *enabled)
        .all(|(reps, stability, _)| {
            *reps > 0 && stability.is_some_and(|days| days >= REVIEW_STABILITY_DAYS)
        });
    if settled { "review" } else { "learning" }
}

/// Whether recordings can be searched for this word.
pub fn is_searchable(word: &str) -> bool {
    word.chars().count() <= MAX_SEARCH_CHARS
        && word.split_whitespace().count() <= MAX_SEARCH_WORDS
        && word.chars().any(char::is_alphabetic)
}

/// What the learner asked for when making a card. Texts are already cleaned.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub sense_id: Option<Uuid>,
    pub pos: Option<String>,
    pub meaning_vi: Option<String>,
    pub meaning_en: Option<String>,
}

/// The values a new card starts with.
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    pub sense_id: Option<Uuid>,
    pub content: Content,
    /// Only fields that have a value.
    pub sources: BTreeMap<Field, Source>,
    /// The dictionary does not know the word.
    pub needs_check: bool,
}

/// The chosen sense is not one of the word's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownSense;

fn put(prepared: &mut Prepared, field: Field, value: FieldValue, source: Source) {
    if !value.is_empty() {
        prepared.content.set(field, value);
        prepared.sources.insert(field, source);
    }
}

/// Fills a new card from the learner's words and from what the dictionary has, without ever
/// mixing a meaning of one language from the learner with the other one from the dictionary.
pub fn prepare(draft: &Draft, entries: &[&FoundEntry]) -> Result<Prepared, UnknownSense> {
    let mut prepared = Prepared {
        needs_check: entries.is_empty(),
        ..Prepared::default()
    };
    let own_meaning = draft.meaning_vi.is_some() || draft.meaning_en.is_some();
    let text = |value: &Option<String>| FieldValue::Text(value.clone());
    let original = |value: Option<&str>| FieldValue::Text(value.map(str::to_owned));

    let chosen = match draft.sense_id {
        Some(sense_id) => Some(
            entries
                .iter()
                .find_map(|entry| {
                    let sense = entry.senses.iter().find(|s| s.sense_id == sense_id)?;
                    Some((*entry, Some(sense)))
                })
                .ok_or(UnknownSense)?,
        ),
        None if own_meaning => None,
        None => {
            let fits = |entry: &&&FoundEntry| draft.pos.as_deref().is_none_or(|p| entry.pos == p);
            // An entry may hold only a pronunciation or a level: pass over it for a meaning.
            let with_meaning = entries.iter().filter(fits).find(|e| !e.senses.is_empty());
            with_meaning
                .or_else(|| entries.iter().find(fits))
                .map(|entry| (*entry, entry.senses.first()))
        }
    };

    let entry = match chosen {
        Some((entry, sense)) => {
            let pos = original(Some(entry.pos));
            put(&mut prepared, Field::Pos, pos, Source::Original);
            if let Some(sense) = sense {
                prepared.sense_id = Some(sense.sense_id);
                if !own_meaning {
                    let vi = original(sense.meaning.vi.as_deref());
                    let en = original(sense.meaning.en.as_deref());
                    put(&mut prepared, Field::MeaningVi, vi, Source::Original);
                    put(&mut prepared, Field::MeaningEn, en, Source::Original);
                }
                let level = original(sense.cefr);
                put(&mut prepared, Field::Cefr, level, Source::Original);
            }
            let family = FieldValue::List(entry.word_family.clone());
            put(&mut prepared, Field::WordFamily, family, Source::Original);
            Some(entry)
        }
        None => {
            let mut parts: Vec<&str> = entries.iter().map(|entry| entry.pos).collect();
            parts.sort_unstable();
            parts.dedup();
            let only = match parts.as_slice() {
                [one] if own_meaning => Some(*one),
                _ => None,
            };
            match &draft.pos {
                Some(_) => put(&mut prepared, Field::Pos, text(&draft.pos), Source::User),
                None => put(&mut prepared, Field::Pos, original(only), Source::Original),
            }
            let pos = prepared.content.pos.clone();
            entries
                .iter()
                .find(|entry| pos.as_deref() == Some(entry.pos))
                .or_else(|| entries.first())
                .filter(|_| own_meaning)
                .copied()
        }
    };
    if own_meaning {
        let vi = text(&draft.meaning_vi);
        let en = text(&draft.meaning_en);
        put(&mut prepared, Field::MeaningVi, vi, Source::User);
        put(&mut prepared, Field::MeaningEn, en, Source::User);
    }
    if let Some(entry) = entry {
        let uk = original(entry.ipa_uk.as_deref());
        let us = original(entry.ipa_us.as_deref());
        put(&mut prepared, Field::IpaUk, uk, Source::Original);
        put(&mut prepared, Field::IpaUs, us, Source::Original);
    }
    Ok(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::lookup::{FoundSense, Meaning};

    fn entry(pos: &'static str, senses: &[(u128, &str)]) -> FoundEntry {
        FoundEntry {
            headword: "word".to_owned(),
            pos,
            ipa_uk: Some(format!("uk-{pos}")),
            ipa_us: None,
            senses: senses
                .iter()
                .map(|(id, meaning)| FoundSense {
                    sense_id: Uuid::from_u128(*id),
                    meaning: Meaning {
                        vi: None,
                        en: Some((*meaning).to_owned()),
                    },
                    examples: Vec::new(),
                    cefr: Some("B1"),
                })
                .collect(),
            word_family: vec!["wordy".to_owned()],
            cambridge_url: String::new(),
        }
    }

    #[test]
    fn f07_r01_the_first_sense_of_the_asked_part_of_speech_is_taken() {
        let noun = entry("noun", &[(1, "a thing")]);
        let verb = entry("verb", &[(2, "to do"), (3, "to redo")]);
        let entries = [&noun, &verb];
        let draft = Draft {
            pos: Some("verb".to_owned()),
            ..Draft::default()
        };
        let prepared = prepare(&draft, &entries).unwrap();
        assert_eq!(prepared.sense_id, Some(Uuid::from_u128(2)));
        assert_eq!(prepared.content.meaning_en.as_deref(), Some("to do"));
        assert_eq!(prepared.content.ipa_uk.as_deref(), Some("uk-verb"));
        assert_eq!(prepared.content.cefr.as_deref(), Some("B1"));

        // A part of speech the word does not have: the word is kept, nothing is guessed.
        let draft = Draft {
            pos: Some("adverb".to_owned()),
            ..Draft::default()
        };
        let prepared = prepare(&draft, &entries).unwrap();
        assert_eq!(prepared.sense_id, None);
        assert!(!prepared.needs_check);
        assert_eq!(prepared.content.pos.as_deref(), Some("adverb"));
        assert_eq!(prepared.content.meaning_en, None);
        assert_eq!(prepared.content.ipa_uk, None);
    }

    #[test]
    fn f07_r01_an_entry_without_a_meaning_is_passed_over() {
        let level_only = entry("noun", &[]);
        let verb = entry("verb", &[(2, "to do")]);
        let prepared = prepare(&Draft::default(), &[&level_only, &verb]).unwrap();
        assert_eq!(prepared.sense_id, Some(Uuid::from_u128(2)));
        assert_eq!(prepared.content.pos.as_deref(), Some("verb"));

        // With nothing better, what the entry knows is still kept.
        let prepared = prepare(&Draft::default(), &[&level_only]).unwrap();
        assert_eq!(prepared.sense_id, None);
        assert_eq!(prepared.content.ipa_uk.as_deref(), Some("uk-noun"));
        assert!(!prepared.needs_check);
    }

    #[test]
    fn f07_r01_a_chosen_sense_keeps_the_learner_meaning_alone() {
        let noun = entry("noun", &[(1, "a thing")]);
        let draft = Draft {
            sense_id: Some(Uuid::from_u128(1)),
            meaning_vi: Some("mine".to_owned()),
            ..Draft::default()
        };
        let prepared = prepare(&draft, &[&noun]).unwrap();
        assert_eq!(prepared.content.meaning_vi.as_deref(), Some("mine"));
        assert_eq!(prepared.content.meaning_en, None);
        assert_eq!(prepared.sources[&Field::MeaningVi], Source::User);
        assert_eq!(prepared.sources[&Field::Pos], Source::Original);
        assert_eq!(prepare(&draft, &[]).unwrap_err(), UnknownSense);
    }

    #[test]
    fn f07_r07_the_fill_wants_empty_fields_the_learner_never_wrote() {
        let content = Content {
            pos: Some("noun".to_owned()),
            ..Content::default()
        };
        let sources = BTreeMap::from([(Field::Cefr, Source::User), (Field::Topic, Source::Ai)]);
        let wanted = wanted(&content, &sources);
        assert!(!wanted.contains(&Field::Pos));
        assert!(!wanted.contains(&Field::Cefr));
        assert!(!wanted.contains(&Field::Note));
        assert!(wanted.contains(&Field::Topic));
        assert_eq!(wanted.len(), 8);
    }

    #[test]
    fn f07_r12_the_stage_follows_the_memories() {
        assert_eq!(stage(&[(0, None, true), (0, None, false)]), "new");
        assert_eq!(stage(&[(1, Some(30.0), true), (0, None, true)]), "learning");
        assert_eq!(
            stage(&[(1, Some(6.9), true), (1, Some(9.0), true)]),
            "learning"
        );
        assert_eq!(stage(&[(1, Some(7.0), true), (0, None, false)]), "review");
    }

    #[test]
    fn f07_r05_only_words_the_search_takes_are_searched() {
        for word in ["a", "car park", "one two three four five", "o'clock 2"] {
            assert!(is_searchable(word), "{word}");
        }
        for word in ["1984", "one two three four five six", &"a".repeat(61)] {
            assert!(!is_searchable(word), "{word}");
        }
    }
}
