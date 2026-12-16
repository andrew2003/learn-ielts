//! Which game a card can be played with and what it shows (F07-R04). Pure: no database, no
//! clock. Everything here is the learner's own text: never logged.

use std::collections::HashSet;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Game, Memory, headword_key};

/// Cards a learner needs before there are games, and before a round can be made.
pub const MIN_CARDS: usize = 8;
/// Wrong choices beside the right one.
const WRONG: usize = 3;

/// What a card brings to a game.
#[derive(Debug, Clone, Copy)]
pub struct Material<'a> {
    pub headword: &'a str,
    pub paraphrases: &'a [String],
    pub collocations: &'a [String],
    /// Oldest first.
    pub sentences: &'a [String],
    pub has_audio: bool,
}

/// Text of the learner's other cards, to pick wrong choices from.
#[derive(Debug, Default)]
pub struct Others {
    pub headwords: Vec<String>,
    pub collocations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub text: String,
    pub correct: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Exercise<'a> {
    pub choices: Vec<Choice>,
    pub synonyms: Vec<String>,
    /// The sentence the game is about, when it is about one.
    pub sentence: Option<&'a str>,
}

/// The games of the queue for a memory.
pub fn games_of(memory: Memory) -> &'static [Game] {
    match memory {
        Memory::Listen => &[Game::CatchSound, Game::TypeByEar],
        Memory::Read => &[Game::SynonymPairs, Game::PatchSentence],
        Memory::Use => &[Game::CollocationMatch],
    }
}

/// The memory a round of this game trains on a card. Without the "use" memory, collocations are
/// practised as reading.
pub fn round_memory(game: Game, use_enabled: bool) -> Memory {
    match game {
        Game::CatchSound | Game::TypeByEar => Memory::Listen,
        Game::CollocationMatch if use_enabled => Memory::Use,
        _ => Memory::Read,
    }
}

/// Whether the word stands in the sentence on its own, not inside another word.
fn holds_word(sentence: &str, word: &str) -> bool {
    let sentence = headword_key(sentence);
    let word = headword_key(word);
    !word.is_empty()
        && sentence.match_indices(&word).any(|(at, found)| {
            let before = sentence[..at].chars().next_back();
            let after = sentence[at + found.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

/// A shuffle that the seed decides.
fn shuffled<T>(mut items: Vec<T>, seed: Uuid, text: impl Fn(&T) -> &str) -> Vec<T> {
    items.sort_by_cached_key(|item| {
        let mut hash = Sha256::new();
        hash.update(seed.as_bytes());
        hash.update(text(item).as_bytes());
        hash.finalize().to_vec()
    });
    items
}

/// The right answer among three others, or nothing when there are not three.
fn choices(right: &str, own: &[String], others: &[String], seed: Uuid) -> Option<Vec<Choice>> {
    let mut seen: HashSet<String> = own.iter().map(|text| headword_key(text)).collect();
    seen.insert(headword_key(right));
    let distinct: Vec<&String> = others
        .iter()
        .filter(|text| seen.insert(headword_key(text)))
        .collect();
    let mut choices: Vec<Choice> = shuffled(distinct, seed, |text| text)
        .into_iter()
        .take(WRONG)
        .map(|text| Choice {
            text: text.clone(),
            correct: false,
        })
        .collect();
    if choices.len() < WRONG {
        return None;
    }
    choices.push(Choice {
        text: right.to_owned(),
        correct: true,
    });
    Some(shuffled(choices, seed, |choice| &choice.text))
}

/// What the game shows for this card; `None` when the card does not fit it.
pub fn exercise<'a>(
    game: Game,
    card: Material<'a>,
    others: &Others,
    seed: Uuid,
) -> Option<Exercise<'a>> {
    let mut exercise = Exercise::default();
    match game {
        Game::Flashcard => {}
        Game::TypeByEar => {
            if !card.has_audio {
                return None;
            }
        }
        Game::CatchSound => {
            if !card.has_audio {
                return None;
            }
            exercise.choices = choices(card.headword, &[], &others.headwords, seed)?;
        }
        Game::SynonymPairs => {
            if card.paraphrases.is_empty() {
                return None;
            }
            exercise.synonyms = card.paraphrases.to_vec();
        }
        Game::PatchSentence => {
            let sentence = card
                .sentences
                .iter()
                .find(|sentence| holds_word(sentence, card.headword))?;
            exercise.sentence = Some(sentence);
            exercise.choices = choices(card.headword, &[], &others.headwords, seed)?;
        }
        Game::CollocationMatch => {
            let own = shuffled(card.collocations.iter().collect(), seed, |text| text);
            let right = own.first()?;
            exercise.choices = choices(right, card.collocations, &others.collocations, seed)?;
        }
    }
    Some(exercise)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    fn others() -> Others {
        Others {
            headwords: strings(&["creator", "crater", "carrier", "CRATER", "curator"]),
            collocations: strings(&["take part", "make sense", "pay attention", "do harm"]),
        }
    }

    fn card<'a>(
        paraphrases: &'a [String],
        collocations: &'a [String],
        sentences: &'a [String],
        has_audio: bool,
    ) -> Material<'a> {
        Material {
            headword: "curator",
            paraphrases,
            collocations,
            sentences,
            has_audio,
        }
    }

    fn texts(exercise: &Exercise<'_>) -> (Vec<String>, Vec<String>) {
        let mut all: Vec<String> = exercise.choices.iter().map(|c| c.text.clone()).collect();
        all.sort();
        let right = exercise
            .choices
            .iter()
            .filter(|choice| choice.correct)
            .map(|choice| choice.text.clone())
            .collect();
        (all, right)
    }

    #[test]
    fn f07_r04_sound_games_need_audio() {
        let seed = Uuid::from_u128(1);
        let silent = card(&[], &[], &[], false);
        let heard = card(&[], &[], &[], true);
        for game in [Game::CatchSound, Game::TypeByEar] {
            assert_eq!(exercise(game, silent, &others(), seed), None);
        }
        let typed = exercise(Game::TypeByEar, heard, &others(), seed).unwrap();
        assert!(typed.choices.is_empty() && typed.synonyms.is_empty());
        let caught = exercise(Game::CatchSound, heard, &others(), seed).unwrap();
        let (all, right) = texts(&caught);
        assert_eq!(all, ["carrier", "crater", "creator", "curator"]);
        assert_eq!(right, ["curator"]);
    }

    #[test]
    fn f07_r04_a_game_needs_its_material_and_three_wrong_choices() {
        let seed = Uuid::from_u128(2);
        let paraphrases = strings(&["keeper"]);
        let collocations = strings(&["museum curator"]);
        let sentences = strings(&["The curators left.", "Ask the Curator."]);
        let full = card(&paraphrases, &collocations, &sentences, false);
        let bare = card(&[], &[], &sentences[..1], false);
        for game in [
            Game::SynonymPairs,
            Game::PatchSentence,
            Game::CollocationMatch,
        ] {
            assert!(exercise(game, full, &others(), seed).is_some(), "{game:?}");
            assert_eq!(exercise(game, bare, &others(), seed), None, "{game:?}");
        }
        let patched = exercise(Game::PatchSentence, full, &others(), seed).unwrap();
        assert_eq!(patched.sentence, Some("Ask the Curator."), "a whole word");
        let matched = exercise(Game::CollocationMatch, full, &others(), seed).unwrap();
        assert_eq!(texts(&matched).1, ["museum curator"]);
        let few = Others {
            headwords: strings(&["a", "b"]),
            collocations: strings(&["a"]),
        };
        for game in [Game::PatchSentence, Game::CollocationMatch] {
            assert_eq!(exercise(game, full, &few, seed), None, "{game:?}");
        }
        assert_eq!(
            exercise(Game::Flashcard, bare, &few, seed),
            Some(Exercise::default())
        );
    }

    #[test]
    fn f07_r04_each_game_trains_its_memory() {
        assert_eq!(round_memory(Game::CatchSound, true), Memory::Listen);
        assert_eq!(round_memory(Game::SynonymPairs, true), Memory::Read);
        assert_eq!(round_memory(Game::CollocationMatch, true), Memory::Use);
        assert_eq!(round_memory(Game::CollocationMatch, false), Memory::Read);
        assert!(!games_of(Memory::Read).contains(&Game::CollocationMatch));
    }
}
