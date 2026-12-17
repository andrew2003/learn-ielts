//! The rules of collocations (F07-R20 to R26): their limits, the steps of learning one, how a
//! typed answer is judged and which phrases go into a session. Pure: no database, no clock.
//! Phrases, sentences and typed answers are the learner's own text: never logged.

use std::collections::HashSet;
use std::ops::Range;

use common::phrase::{has_matchable_word, phrase_in_sentence, ranges_in_sentence};
use time::OffsetDateTime;
use uuid::Uuid;

use super::headword_key;

pub const MIN_WORDS: usize = 2;
pub const MAX_WORDS: usize = 6;
pub const MAX_PHRASE_CHARS: usize = 100;
pub const MAX_PAIRING_CHARS: usize = 100;
pub const MAX_VARIANTS: usize = 5;
pub const MAX_VARIANT_CHARS: usize = 100;
pub const MAX_ANSWER_CHARS: usize = 500;
pub const DEFAULT_SESSION: usize = 10;
pub const MAX_SESSION: usize = 20;
/// New phrases started in one study day, and new items of any kind.
const NEW_PHRASES_A_DAY: usize = 3;
const NEW_ITEMS_A_DAY: usize = 10;
/// The meaning key of every collocation card. The key of a word meaning always starts with
/// `sense:` or `text:`, so a phrase and a word of the same spelling are two cards.
pub const MEANING_KEY: &str = "phrase";
const BLANK: &str = "____";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    VerbNoun,
    AdjNoun,
    NounNoun,
    AdvAdj,
    VerbPrep,
    AdjOrNounPrep,
}

/// Whether Vietnamese puts the same words together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum L1Match {
    Same,
    Different,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Register {
    Formal,
    Neutral,
    Informal,
}

/// The step a phrase is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Notice,
    Contrast,
    Recall,
    Produce,
    Done,
}

/// What a session asks: a step of learning, or a learned phrase met again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Notice,
    Contrast,
    Recall,
    Produce,
    Revisit,
}

names!(Pattern {
    VerbNoun => "verb_noun",
    AdjNoun => "adj_noun",
    NounNoun => "noun_noun",
    AdvAdj => "adv_adj",
    VerbPrep => "verb_prep",
    AdjOrNounPrep => "adj_or_noun_prep",
});
names!(L1Match { Same => "same", Different => "different", Unknown => "unknown" });
names!(Register { Formal => "formal", Neutral => "neutral", Informal => "informal" });
names!(Step {
    Notice => "notice",
    Contrast => "contrast",
    Recall => "recall",
    Produce => "produce",
    Done => "done",
});
names!(Asked {
    Notice => "notice",
    Contrast => "contrast",
    Recall => "recall",
    Produce => "produce",
    Revisit => "revisit",
});

impl Step {
    pub fn asked(self) -> Asked {
        match self {
            Self::Notice => Asked::Notice,
            Self::Contrast => Asked::Contrast,
            Self::Recall => Asked::Recall,
            Self::Produce => Asked::Produce,
            Self::Done => Asked::Revisit,
        }
    }
}

/// A phrase to save, its spaces collapsed: 2 to 6 words, one line, and at least one word that a
/// sentence can be searched for.
pub fn phrase(text: &str) -> Option<String> {
    if text.trim().chars().any(char::is_control) {
        return None;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let joined = words.join(" ");
    let fits = (MIN_WORDS..=MAX_WORDS).contains(&words.len())
        && joined.chars().count() <= MAX_PHRASE_CHARS
        && has_matchable_word(&joined);
    fits.then_some(joined)
}

/// The verb of a phrase that starts with one. Two phrases of one verb are not learned together.
pub fn verb_key(phrase: &str, pattern: Pattern) -> Option<String> {
    matches!(pattern, Pattern::VerbNoun | Pattern::VerbPrep)
        .then(|| headword_key(phrase))
        .and_then(|key| key.split(' ').next().map(str::to_owned))
}

/// A typed answer as it is compared: case, spaces, apostrophes and a final stop do not matter.
pub fn typed(text: &str) -> String {
    let key = headword_key(&text.replace('\u{2019}', "'"));
    key.trim_end_matches(['.', '!', '?']).trim_end().to_owned()
}

/// Whether the sentence uses the phrase, in any of its forms.
pub fn is_used_in(phrase: &str, sentence: &str) -> bool {
    phrase_in_sentence(phrase, sentence)
}

/// The sentence with every word of the phrase, or of another accepted way to say it, replaced
/// by a blank. `None` when none of them is in it: showing it could give the answer away.
pub fn blanked(sentence: &str, accepted: &[&str]) -> Option<String> {
    let mut ranges: Vec<Range<usize>> = accepted
        .iter()
        .filter_map(|phrase| ranges_in_sentence(phrase, sentence))
        .flatten()
        .collect();
    if ranges.is_empty() {
        return None;
    }
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut out = String::with_capacity(sentence.len());
    let mut from = 0;
    for range in ranges {
        if range.start >= from {
            out.push_str(sentence.get(from..range.start)?);
            out.push_str(BLANK);
        }
        from = from.max(range.end);
    }
    out.push_str(sentence.get(from..)?);
    Some(out)
}

/// A phrase that could go into a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub card_id: Uuid,
    pub step: Step,
    /// It was put in a session before.
    pub started: bool,
    pub l1_match: L1Match,
    pub verb_key: Option<String>,
    pub topic: Option<String>,
    pub created_at: OffsetDateTime,
    /// When the "use" memory is due.
    pub use_due_at: Option<OffsetDateTime>,
}

fn difference(l1_match: L1Match) -> u8 {
    match l1_match {
        L1Match::Different => 0,
        L1Match::Unknown => 1,
        L1Match::Same => 2,
    }
}

/// The phrases of a session, in order: those half learned, then new ones (those unlike
/// Vietnamese first), then learned ones that are due. No two share a verb or a topic. At most
/// `new_left` phrases are started.
pub fn pick(
    mut candidates: Vec<Candidate>,
    limit: usize,
    new_left: usize,
    now: OffsetDateTime,
) -> Vec<Candidate> {
    let group = |candidate: &Candidate| match (candidate.step, candidate.started) {
        (Step::Done, _) => candidate.use_due_at.filter(|due| *due <= now).map(|_| 2_u8),
        (_, true) => Some(0),
        (Step::Notice, false) => Some(1),
        (_, false) => Some(0),
    };
    candidates.retain(|candidate| group(candidate).is_some());
    candidates.sort_by_key(|candidate| {
        let group = group(candidate);
        let by_difference = match group {
            Some(0) => 0,
            _ => difference(candidate.l1_match),
        };
        let at = match group {
            Some(2) => candidate.use_due_at.unwrap_or(candidate.created_at),
            _ => candidate.created_at,
        };
        (group, by_difference, at, candidate.card_id)
    });

    let mut verbs: HashSet<String> = HashSet::new();
    let mut topics: HashSet<String> = HashSet::new();
    let mut started = 0;
    let mut chosen = Vec::new();
    for candidate in candidates {
        if chosen.len() >= limit {
            break;
        }
        let is_new = group(&candidate) == Some(1);
        let shares = candidate
            .verb_key
            .as_ref()
            .is_some_and(|v| verbs.contains(v))
            || candidate.topic.as_ref().is_some_and(|t| topics.contains(t));
        if shares || (is_new && started >= new_left) {
            continue;
        }
        started += usize::from(is_new);
        verbs.extend(candidate.verb_key.clone());
        topics.extend(candidate.topic.clone());
        chosen.push(candidate);
    }
    chosen
}

/// How many new phrases may still be started today.
pub fn new_allowance(phrases_today: usize, words_today: usize) -> usize {
    let phrases = NEW_PHRASES_A_DAY.saturating_sub(phrases_today);
    phrases.min(NEW_ITEMS_A_DAY.saturating_sub(words_today))
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    #[test]
    fn f07_r21_a_phrase_has_two_to_six_words() {
        assert_eq!(
            phrase("  make   progress ").as_deref(),
            Some("make progress")
        );
        assert_eq!(phrase("a b c d e f g"), None);
        for bad in ["progress", "the a", "make\nprogress", ""] {
            assert_eq!(phrase(bad), None, "{bad}");
        }
        assert_eq!(
            verb_key("Depend on", Pattern::VerbPrep).as_deref(),
            Some("depend")
        );
        assert_eq!(verb_key("heavy rain", Pattern::AdjNoun), None);
    }

    #[test]
    fn f07_r24_an_answer_is_compared_without_case_and_stops() {
        assert_eq!(typed(" Make  Progress. "), "make progress");
        assert_eq!(typed("do one\u{2019}s best!"), "do one's best");
        assert_eq!(typed("?!"), "");
    }

    #[test]
    fn f07_r24_every_word_of_the_phrase_is_blanked() {
        assert_eq!(
            blanked("We made good progress.", &["make progress"]).as_deref(),
            Some("We ____ good ____.")
        );
        assert_eq!(
            blanked(
                "Take a decision now.",
                &["make a decision", "take a decision"]
            )
            .as_deref(),
            Some("____ a ____ now.")
        );
        assert_eq!(blanked("Nothing here.", &["make progress"]), None);
    }

    #[test]
    fn f07_r25_half_learned_phrases_come_before_new_ones() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(100);
        let candidate = |id: u128, step: Step, started: bool| Candidate {
            card_id: Uuid::from_u128(id),
            step,
            started,
            l1_match: L1Match::Unknown,
            verb_key: None,
            topic: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            use_due_at: (step == Step::Done).then_some(now - Duration::days(1)),
        };
        let chosen = pick(
            vec![
                candidate(1, Step::Done, true),
                candidate(2, Step::Notice, false),
                candidate(3, Step::Recall, true),
                candidate(4, Step::Notice, false),
            ],
            10,
            1,
            now,
        );
        let ids: Vec<u128> = chosen.iter().map(|c| c.card_id.as_u128()).collect();
        assert_eq!(ids, [3, 2, 1]);
        assert_eq!(new_allowance(0, 0), 3);
        assert_eq!(new_allowance(1, 9), 1);
        assert_eq!(new_allowance(0, 12), 0);
    }
}
