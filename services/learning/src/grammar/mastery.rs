//! What finishing a lesson or a review does to a learner's standing on a topic. Pure: the
//! caller reads the standing and the earlier results, and writes what this returns.
//!
//! The highest level this unit ever writes is "good at exercises"; "usable" waits for Writing
//! and Speaking. A review moves the stage and the next date only when the topic was due.

use time::{Date, Duration, OffsetDateTime};

use super::Mastery;

/// Days to the next review after reaching a stage (stage 5 repeats the last one).
pub const INTERVAL_DAYS: [i64; 5] = [1, 3, 7, 16, 35];
/// Counted answers a review needs before it counts.
pub const MIN_ANSWERS: i64 = 6;
/// A review at least this good (percent) moves the stage up.
pub const GOOD_PERCENT: i64 = 80;
/// A review below this (percent) is poor.
pub const POOR_PERCENT: i64 = 60;
pub const MAX_STAGE: i16 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lesson,
    Review,
}

/// The learner's standing before the session finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub level: Mastery,
    pub stage: i16,
    pub next_review_at: Option<OffsetDateTime>,
}

/// One result of a round on this topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Round {
    pub study_day: Date,
    pub answered: i64,
    pub correct: i64,
}

impl Round {
    pub fn is_good(self) -> bool {
        self.answered > 0 && self.correct * 100 >= GOOD_PERCENT * self.answered
    }

    pub fn is_poor(self) -> bool {
        self.answered > 0 && self.correct * 100 < POOR_PERCENT * self.answered
    }
}

/// What to write for the topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Put {
    pub level: Mastery,
    pub stage: i16,
    pub next_review_at: Option<OffsetDateTime>,
}

/// Whether the result of this round is kept (only a review with enough answers).
pub fn records_result(kind: Kind, answered: i64) -> bool {
    kind == Kind::Review && answered >= MIN_ANSWERS
}

fn interval(stage: i16) -> i64 {
    let index = usize::try_from(stage)
        .unwrap_or(0)
        .min(INTERVAL_DAYS.len() - 1);
    INTERVAL_DAYS[index]
}

/// The instant a study day starts, `days` after `today`.
fn start_of(today: Date, days: i64, day_start: fn(Date) -> OffsetDateTime) -> OffsetDateTime {
    day_start(today.saturating_add(Duration::days(days)))
}

/// What to write after a lesson or a review, or `None` when nothing changes.
///
/// `recent` holds the results of the topic newest first and, for a review that records its
/// result, starts with the result of this round.
pub struct Input<'a> {
    pub kind: Kind,
    pub answered: i64,
    pub correct: i64,
    pub current: Option<Standing>,
    pub recent: &'a [Round],
    pub today: Date,
    pub now: OffsetDateTime,
    pub day_start: fn(Date) -> OffsetDateTime,
}

pub fn plan(input: &Input<'_>) -> Option<Put> {
    match (input.kind, input.current) {
        (Kind::Lesson, None) => Some(Put {
            level: Mastery::Learning,
            stage: 0,
            next_review_at: Some(start_of(input.today, INTERVAL_DAYS[0], input.day_start)),
        }),
        (Kind::Lesson, Some(_)) | (Kind::Review, None) => None,
        (Kind::Review, Some(current)) => {
            if !records_result(Kind::Review, input.answered) || current.level == Mastery::Usable {
                return None;
            }
            let round = Round {
                study_day: input.today,
                answered: input.answered,
                correct: input.correct,
            };
            let due = current.next_review_at.is_none_or(|date| date <= input.now);
            let mut stage = current.stage;
            let mut next_review_at = current.next_review_at;
            if due {
                stage = if round.is_good() {
                    (current.stage + 1).min(MAX_STAGE)
                } else if round.is_poor() {
                    0
                } else {
                    current.stage
                };
                next_review_at = Some(start_of(input.today, interval(stage), input.day_start));
            }
            Some(Put {
                level: next_level(current.level, input.recent),
                stage,
                next_review_at,
            })
        }
    }
}

/// What to write when a learner who is "good at exercises" keeps making the same mistake: one
/// level back, the first stage, and the review comes no later than the next study day.
/// `repeated_since_rise` is whether a code of the topic was made often enough after the level
/// last changed, so it happens once for each rise.
pub fn step_back(
    level: Mastery,
    repeated_since_rise: bool,
    today: Date,
    next_review_at: Option<OffsetDateTime>,
    day_start: fn(Date) -> OffsetDateTime,
) -> Option<Put> {
    if level != Mastery::GoodAtExercises || !repeated_since_rise {
        return None;
    }
    let tomorrow = start_of(today, 1, day_start);
    Some(Put {
        level: Mastery::Learning,
        stage: 0,
        next_review_at: Some(next_review_at.map_or(tomorrow, |due| due.min(tomorrow))),
    })
}

/// "Good at exercises" after two good rounds on two different study days; one step back after
/// two poor rounds in a row.
fn next_level(level: Mastery, recent: &[Round]) -> Mastery {
    let (Some(latest), Some(before)) = (recent.first(), recent.get(1)) else {
        return level;
    };
    match level {
        Mastery::Learning
            if latest.is_good() && before.is_good() && latest.study_day != before.study_day =>
        {
            Mastery::GoodAtExercises
        }
        Mastery::GoodAtExercises if latest.is_poor() && before.is_poor() => Mastery::Learning,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    fn date_of(day: u8) -> Date {
        Date::from_calendar_date(2027, Month::March, day).unwrap()
    }

    fn utc(day: u8, hour: u8) -> OffsetDateTime {
        date_of(day).with_hms(hour, 0, 0).unwrap().assume_utc()
    }

    fn start(day: Date) -> OffsetDateTime {
        day.midnight().assume_utc()
    }

    fn round(day: Date, answered: i64, correct: i64) -> Round {
        Round {
            study_day: day,
            answered,
            correct,
        }
    }

    fn review(
        answered: i64,
        correct: i64,
        current: Option<Standing>,
        recent: &[Round],
    ) -> Option<Put> {
        plan(&Input {
            kind: Kind::Review,
            answered,
            correct,
            current,
            recent,
            today: date_of(10),
            now: utc(10, 8),
            day_start: start,
        })
    }

    #[test]
    fn f08_r11_repeated_errors_after_the_rise_step_one_level_back_once() {
        let today = date_of(10);
        let tomorrow = start(date_of(11));
        let back = step_back(
            Mastery::GoodAtExercises,
            true,
            today,
            Some(utc(20, 0)),
            start,
        );
        assert_eq!(
            back,
            Some(Put {
                level: Mastery::Learning,
                stage: 0,
                next_review_at: Some(tomorrow)
            })
        );
        let sooner = utc(10, 20);
        let kept = step_back(Mastery::GoodAtExercises, true, today, Some(sooner), start);
        assert_eq!(kept.and_then(|put| put.next_review_at), Some(sooner));
        assert_eq!(
            step_back(Mastery::GoodAtExercises, false, today, None, start),
            None
        );
        assert_eq!(step_back(Mastery::Learning, true, today, None, start), None);
        assert_eq!(step_back(Mastery::Usable, true, today, None, start), None);
    }

    fn standing(level: Mastery, stage: i16, due: OffsetDateTime) -> Option<Standing> {
        Some(Standing {
            level,
            stage,
            next_review_at: Some(due),
        })
    }

    #[test]
    fn f08_r03_the_boundaries_are_whole_numbers() {
        let at = |answered, correct| round(date_of(10), answered, correct);
        assert!(at(100, 80).is_good());
        assert!(!at(100, 79).is_good());
        assert!(!at(100, 60).is_poor());
        assert!(at(100, 59).is_poor());
        assert!(at(8, 7).is_good());
        assert!(!at(8, 6).is_good());
        assert!(!at(8, 6).is_poor());
        assert!(at(8, 4).is_poor());
        assert!(!at(0, 0).is_good());
    }

    #[test]
    fn f08_r03_a_first_lesson_starts_the_topic_tomorrow() {
        let put = plan(&Input {
            kind: Kind::Lesson,
            answered: 3,
            correct: 1,
            current: None,
            recent: &[],
            today: date_of(10),
            now: utc(10, 8),
            day_start: start,
        });
        assert_eq!(
            put,
            Some(Put {
                level: Mastery::Learning,
                stage: 0,
                next_review_at: Some(utc(11, 0)),
            })
        );
    }

    #[test]
    fn f08_r03_a_lesson_of_a_known_topic_changes_nothing() {
        let current = standing(Mastery::GoodAtExercises, 3, utc(20, 0));
        let put = plan(&Input {
            kind: Kind::Lesson,
            answered: 8,
            correct: 8,
            current,
            recent: &[],
            today: date_of(10),
            now: utc(10, 8),
            day_start: start,
        });
        assert_eq!(put, None);
    }

    #[test]
    fn f08_r03_a_good_due_review_moves_up_with_the_interval_of_the_new_stage() {
        let due = utc(10, 0);
        for (stage, expected_stage, days) in [
            (0, 1, 3),
            (1, 2, 7),
            (2, 3, 16),
            (3, 4, 35),
            (4, 5, 35),
            (5, 5, 35),
        ] {
            let current = standing(Mastery::Learning, stage, due);
            let today = round(date_of(10), 8, 8);
            let put = review(8, 8, current, &[today]).unwrap();
            assert_eq!(put.stage, expected_stage);
            let expected = start(date_of(10).saturating_add(Duration::days(days)));
            assert_eq!(put.next_review_at, Some(expected), "stage {stage}");
        }
    }

    #[test]
    fn f08_r03_a_middle_review_keeps_the_stage_and_a_poor_one_resets_it() {
        let due = utc(10, 0);
        let current = standing(Mastery::Learning, 3, due);
        let middle = review(8, 6, current, &[round(date_of(10), 8, 6)]).unwrap();
        assert_eq!(middle.stage, 3);
        assert_eq!(middle.next_review_at, Some(utc(26, 0)));
        let poor = review(8, 4, current, &[round(date_of(10), 8, 4)]).unwrap();
        assert_eq!(poor.stage, 0);
        assert_eq!(poor.next_review_at, Some(utc(11, 0)));
    }

    #[test]
    fn f08_r03_an_early_review_moves_neither_stage_nor_date() {
        let later = utc(11, 0);
        let current = standing(Mastery::Learning, 2, later);
        let put = review(8, 8, current, &[round(date_of(10), 8, 8)]).unwrap();
        assert_eq!(put.stage, 2);
        assert_eq!(put.next_review_at, Some(later));
    }

    #[test]
    fn f08_r03_a_short_review_or_none_known_changes_nothing() {
        let current = standing(Mastery::Learning, 2, utc(10, 0));
        assert_eq!(review(5, 5, current, &[]), None);
        assert!(!records_result(Kind::Review, 5));
        assert!(records_result(Kind::Review, 6));
        assert!(!records_result(Kind::Lesson, 8));
        assert_eq!(review(8, 8, None, &[]), None);
    }

    #[test]
    fn f08_r03_good_at_exercises_needs_two_good_rounds_on_two_days() {
        let day1 = date_of(9);
        let day2 = date_of(10);
        let due = utc(10, 0);
        let current = standing(Mastery::Learning, 1, due);
        let same_day = [round(day2, 8, 8), round(day2, 8, 8)];
        assert_eq!(
            review(8, 8, current, &same_day).unwrap().level,
            Mastery::Learning
        );
        let two_days = [round(day2, 8, 8), round(day1, 8, 7)];
        assert_eq!(
            review(8, 8, current, &two_days).unwrap().level,
            Mastery::GoodAtExercises
        );
        let between = [round(day2, 8, 8), round(day1, 8, 6)];
        assert_eq!(
            review(8, 8, current, &between).unwrap().level,
            Mastery::Learning
        );
    }

    #[test]
    fn f08_r11_two_poor_rounds_step_one_level_back_and_never_further() {
        let due = utc(10, 0);
        let good = standing(Mastery::GoodAtExercises, 3, due);
        let one_poor = [round(date_of(10), 8, 4)];
        assert_eq!(
            review(8, 4, good, &one_poor).unwrap().level,
            Mastery::GoodAtExercises
        );
        let two_poor = [round(date_of(10), 8, 4), round(date_of(9), 8, 3)];
        let put = review(8, 4, good, &two_poor).unwrap();
        assert_eq!(put.level, Mastery::Learning);
        let learning = standing(Mastery::Learning, 0, due);
        assert_eq!(
            review(8, 4, learning, &two_poor).unwrap().level,
            Mastery::Learning
        );
    }

    #[test]
    fn f08_r03_usable_is_never_touched() {
        let current = standing(Mastery::Usable, 4, utc(10, 0));
        let recent = [round(date_of(10), 8, 8)];
        assert_eq!(review(8, 8, current, &recent), None);
    }
}
