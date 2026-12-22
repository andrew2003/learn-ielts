//! The rules of the guided 20-minute listening session (F03-R01, R04, R23; F07-R11): its steps,
//! the part that is open, the lesson that is picked, the words to look at and why now. Pure: no
//! database, no clock, no call.

use std::cmp::Reverse;
use std::collections::HashSet;

use uuid::Uuid;

use crate::content::{LessonSource, ListeningPart};
use crate::planner::{Reason, SKILL_WINDOW_DAYS};

pub const MAX_PART: i32 = 4;
/// A finished session with at least this share of right answers opens the next part.
pub const PASS_PERCENT: i64 = 70;
/// Fewer questions than this say nothing about the part.
pub const MIN_QUESTIONS: i32 = 5;
/// Most words shown.
pub const MAX_KEYWORDS: usize = 8;
/// With fewer new words than this, words the learner already has a card for fill up to it.
pub const MIN_KEYWORDS: usize = 5;
/// Words of the transcript looked up in the dictionary at most.
pub const MAX_LOOKUPS: usize = 200;
pub const MAX_POSITION_MS: i64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Keywords,
    Listen,
    Diagnose,
    Fix,
    WrapUp,
}

/// The steps in order with their planned minutes. The clock is soft.
pub const STEPS: [(Step, u32); 5] = [
    (Step::Keywords, 3),
    (Step::Listen, 4),
    (Step::Diagnose, 6),
    (Step::Fix, 5),
    (Step::WrapUp, 2),
];

impl Step {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keywords => "keywords",
            Self::Listen => "listen",
            Self::Diagnose => "diagnose",
            Self::Fix => "fix",
            Self::WrapUp => "wrap_up",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        STEPS
            .iter()
            .map(|(step, _)| *step)
            .find(|step| step.as_str() == text)
    }
}

/// Right answers out of the questions of the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    pub correct: i32,
    pub total: i32,
}

impl Score {
    fn passes(self) -> bool {
        self.total >= MIN_QUESTIONS
            && i64::from(self.correct) * 100 >= i64::from(self.total) * PASS_PERCENT
    }
}

/// The highest part offered: 1, raised past every part the learner passed. It never goes down.
pub fn open_part(finished: &[(i32, Score)]) -> i32 {
    finished
        .iter()
        .filter(|(_, score)| score.passes())
        .map(|(part, _)| (part + 1).min(MAX_PART))
        .fold(1, i32::max)
}

/// The lessons of `part` the learner has not used, the best one first: not done, their own test,
/// with a transcript, the AI level nearest theirs, then the oldest.
pub fn ranked<'a>(
    lessons: &'a [ListeningPart],
    part: i32,
    used: &HashSet<(Uuid, i32)>,
    level: u8,
) -> Vec<&'a ListeningPart> {
    let mut left: Vec<&ListeningPart> = lessons
        .iter()
        .filter(|lesson| !used.contains(&(lesson.section_id, part)))
        .collect();
    left.sort_by_key(|lesson| {
        let ai = lesson.source == LessonSource::AiMade;
        let distance = lesson
            .level
            .filter(|_| ai)
            .map_or(0, |found| (found - i32::from(level)).abs());
        (
            lesson.done,
            ai,
            !lesson.has_transcript,
            distance,
            lesson.created_at,
            lesson.number.unwrap_or(i32::MAX),
            lesson.section_id,
        )
    });
    left
}

/// The words to look at before listening. `words` are those with a meaning, in the order they
/// are first said; `held` those the learner has a card for. New words come first, the longest
/// first; the chosen ones are returned in the order they are said.
pub fn keywords(words: &[String], held: &HashSet<String>) -> Vec<String> {
    let mut ranked: Vec<(usize, &String)> = words.iter().enumerate().collect();
    ranked
        .sort_by_key(|(place, word)| (held.contains(*word), Reverse(word.chars().count()), *place));
    let new = ranked
        .iter()
        .filter(|(_, word)| !held.contains(*word))
        .count();
    ranked.truncate(new.clamp(MIN_KEYWORDS, MAX_KEYWORDS));
    ranked.sort_by_key(|(place, _)| *place);
    ranked.into_iter().map(|(_, word)| word.clone()).collect()
}

/// Why listening is proposed now.
pub fn reason(days_since_listening: Option<i64>, weakest_skill: Option<&str>) -> Reason {
    match days_since_listening {
        Some(days) if days >= SKILL_WINDOW_DAYS => Reason::skill_not_seen("listening", days),
        _ if weakest_skill == Some("listening") => Reason::weak_skill("listening"),
        _ => Reason::next_part("listening"),
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn f03_r23_keywords_prefer_words_without_a_card_and_stay_between_5_and_8() {
        let all = words(&[
            "aaaaa",
            "bbbbbbbbbbbbbb",
            "cccccc",
            "ddddddd",
            "eeeeeeee",
            "fffffffff",
            "gggggggggg",
            "hhhhhhhhhhh",
            "iiiiiiiiiiii",
            "jjjjjj",
        ]);
        let none = HashSet::new();
        assert_eq!(
            keywords(&all, &none),
            words(&[
                "bbbbbbbbbbbbbb",
                "cccccc",
                "ddddddd",
                "eeeeeeee",
                "fffffffff",
                "gggggggggg",
                "hhhhhhhhhhh",
                "iiiiiiiiiiii",
            ]),
            "8 longest, ties by first seen, shown in order"
        );

        let held: HashSet<String> = all.iter().skip(3).cloned().collect();
        assert_eq!(
            keywords(&all, &held),
            words(&[
                "aaaaa",
                "bbbbbbbbbbbbbb",
                "cccccc",
                "hhhhhhhhhhh",
                "iiiiiiiiiiii",
            ]),
            "3 new words, filled with held ones up to 5"
        );
        let held: HashSet<String> = all.iter().skip(6).cloned().collect();
        assert_eq!(
            keywords(&all, &held).len(),
            6,
            "6 new words and no held one"
        );
        assert_eq!(keywords(&all[..3], &none), &all[..3], "too few to fill");
        assert!(keywords(&[], &none).is_empty());
    }

    #[test]
    fn f03_r01_the_open_part_rises_with_70_percent_of_at_least_5_questions() {
        let score = |correct, total| Score { correct, total };
        assert_eq!(open_part(&[]), 1);
        assert_eq!(open_part(&[(1, score(7, 10))]), 2);
        assert_eq!(open_part(&[(1, score(6, 10))]), 1);
        assert_eq!(open_part(&[(1, score(4, 4))]), 1);
        assert_eq!(open_part(&[(1, score(5, 5))]), 2);
        assert_eq!(open_part(&[(3, score(9, 10)), (1, score(9, 10))]), 4);
        assert_eq!(open_part(&[(4, score(10, 10))]), 4);
    }

    #[test]
    fn f03_r04_the_own_undone_lesson_with_a_transcript_comes_first() {
        let lesson = |source, done, has_transcript, level, day: i64| ListeningPart {
            test_id: Uuid::now_v7(),
            section_id: Uuid::now_v7(),
            version_id: Uuid::now_v7(),
            source,
            level,
            has_transcript,
            done,
            created_at: OffsetDateTime::UNIX_EPOCH + time::Duration::days(day),
            number: None,
        };
        let own = LessonSource::Own;
        let ai = LessonSource::AiMade;
        let lessons = [
            lesson(ai, false, true, Some(3), 1),
            lesson(own, true, true, None, 1),
            lesson(own, false, false, None, 1),
            lesson(ai, false, true, Some(2), 9),
            lesson(own, false, true, None, 5),
            lesson(own, false, true, None, 4),
        ];
        let order: Vec<Uuid> = ranked(&lessons, 1, &HashSet::new(), 2)
            .iter()
            .map(|found| found.section_id)
            .collect();
        let expected: Vec<Uuid> = [5, 4, 2, 3, 0, 1]
            .iter()
            .map(|index| lessons[*index].section_id)
            .collect();
        assert_eq!(order, expected);
        let used = HashSet::from([(lessons[5].section_id, 1), (lessons[4].section_id, 2)]);
        assert_eq!(
            ranked(&lessons, 1, &used, 2)[0].section_id,
            lessons[4].section_id,
            "used on this part only"
        );
    }

    #[test]
    fn f03_r01_the_reason() {
        assert_eq!(reason(Some(6), Some("listening")).code, "SKILL_NOT_SEEN");
        assert_eq!(reason(Some(5), Some("listening")).code, "WEAK_SKILL");
        assert_eq!(reason(None, Some("reading")).code, "NEXT_PART");
        assert_eq!(reason(None, None).code, "NEXT_PART");
    }
}
