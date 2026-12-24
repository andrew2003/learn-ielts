//! When a card comes back. The state of one memory of one card is the replay of its whole review
//! log with FSRS: only the first review of a study day schedules. Pure: no database, no clock.

use std::collections::HashSet;

use fsrs::{FSRS, FSRS6_DEFAULT_PARAMETERS, MemoryState};
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use super::{Game, Rating};

/// A study day is the calendar day at UTC+07:00 (Vietnam has no summer time).
pub const STUDY_UTC_OFFSET_MINUTES: i64 = 420;
/// The version of the parameters a state was computed with. The parameters of version 1 are the
/// FSRS-6 defaults with the retentions below and no fuzz; later ones are fitted to a learner.
pub const PARAMS_VERSION: i32 = 1;
const DESIRED_RETENTION: f32 = 0.90;
/// For what Vietnamese puts differently (F07-R24): it is asked again sooner.
const HIGHER_RETENTION: f32 = 0.93;
/// No card is put further away than this.
const MAX_INTERVAL_DAYS: i64 = 36_500;

fn study_offset() -> Duration {
    Duration::minutes(STUDY_UTC_OFFSET_MINUTES)
}

/// The study day of an instant.
pub fn local_date(at: OffsetDateTime) -> Date {
    at.to_offset(UtcOffset::UTC)
        .saturating_add(study_offset())
        .date()
}

/// The instant a study day starts, in UTC.
pub(crate) fn day_start(day: Date) -> OffsetDateTime {
    day.midnight().assume_utc().saturating_sub(study_offset())
}

/// The rating that schedules. A multiple-choice game never gives `easy`.
pub fn effective_rating(game: Game, rating: Rating) -> Rating {
    let multiple_choice = matches!(
        game,
        Game::CatchSound | Game::SynonymPairs | Game::CollocationMatch
    );
    if multiple_choice && rating == Rating::Easy {
        Rating::Good
    } else {
        rating
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Review { game: Game, rating: Rating },
    Undo { undo_op_id: Uuid },
}

/// One row of the log of a card and memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogEntry {
    pub op_id: Uuid,
    pub reviewed_at: OffsetDateTime,
    /// The study day stored with the review.
    pub local_date: Date,
    pub op: Op,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    pub stability: f32,
    pub stability_fast: f32,
    pub difficulty: f32,
    pub due_at: OffsetDateTime,
    /// The date the schedule chose; `due_at` is earlier while a forgotten card is relearned.
    pub scheduled_due_at: OffsetDateTime,
    pub last_scheduled_day: Date,
    pub reps: i32,
    pub lapses: i32,
    pub params_version: i32,
}

/// How sure the learner should be to still know a card when it comes back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Retention {
    #[default]
    Usual,
    Higher,
}

impl Retention {
    fn value(self) -> f32 {
        match self {
            Self::Usual => DESIRED_RETENTION,
            Self::Higher => HIGHER_RETENTION,
        }
    }
}

/// The FSRS parameters of one learner, with their version.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameters {
    pub version: i32,
    pub values: Vec<f32>,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            version: PARAMS_VERSION,
            values: FSRS6_DEFAULT_PARAMETERS.to_vec(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the schedule cannot be computed")]
pub struct ScheduleError;

/// The state after the whole log, in any input order. `None` when no review is left.
pub fn replay(log: &[LogEntry]) -> Result<Option<State>, ScheduleError> {
    replay_with(log, Retention::Usual)
}

/// The same for a card with a retention of its own.
pub fn replay_with(log: &[LogEntry], retention: Retention) -> Result<Option<State>, ScheduleError> {
    replay_using(log, retention, &Parameters::default())
}

/// The same with the parameters of the learner.
pub fn replay_using(
    log: &[LogEntry],
    retention: Retention,
    parameters: &Parameters,
) -> Result<Option<State>, ScheduleError> {
    let undone: HashSet<Uuid> = log
        .iter()
        .filter_map(|entry| match entry.op {
            Op::Undo { undo_op_id } => Some(undo_op_id),
            Op::Review { .. } => None,
        })
        .collect();
    let mut reviews: Vec<(&LogEntry, Rating)> = log
        .iter()
        .filter(|entry| !undone.contains(&entry.op_id))
        .filter_map(|entry| match entry.op {
            Op::Review { game, rating } => Some((entry, effective_rating(game, rating))),
            Op::Undo { .. } => None,
        })
        .collect();
    reviews.sort_by_key(|(entry, _)| (entry.reviewed_at, entry.op_id));

    let model = FSRS::new(&parameters.values).map_err(|_| ScheduleError)?;
    let mut state = None;
    for (entry, rating) in reviews {
        state = Some(apply(
            &model,
            state,
            entry,
            rating,
            retention,
            parameters.version,
        )?);
    }
    Ok(state)
}

/// The date each rating would give for a review made at `at`, in the order again, hard, good,
/// easy: what the log would replay to with that review added.
pub fn next_due(
    log: &[LogEntry],
    game: Game,
    at: OffsetDateTime,
    retention: Retention,
    parameters: &Parameters,
) -> Result<[OffsetDateTime; 4], ScheduleError> {
    let mut log = log.to_vec();
    let mut due = [at; 4];
    let ratings = [Rating::Again, Rating::Hard, Rating::Good, Rating::Easy];
    for (due, rating) in due.iter_mut().zip(ratings) {
        log.push(LogEntry {
            op_id: Uuid::max(),
            reviewed_at: at,
            local_date: local_date(at),
            op: Op::Review { game, rating },
        });
        if let Some(state) = replay_using(&log, retention, parameters)? {
            *due = state.due_at;
        }
        log.pop();
    }
    Ok(due)
}

/// One review newer than everything already in `state`.
fn apply(
    model: &FSRS,
    state: Option<State>,
    entry: &LogEntry,
    rating: Rating,
    retention: Retention,
    params_version: i32,
) -> Result<State, ScheduleError> {
    let day = entry.local_date;
    let forgot = rating == Rating::Again;

    // A later review of the same day does not schedule: it only brings a forgotten card back,
    // or puts it back on its date.
    if let Some(mut current) = state
        && day <= current.last_scheduled_day
    {
        current.params_version = params_version;
        current.due_at = if forgot {
            entry.reviewed_at
        } else {
            current.scheduled_due_at
        };
        return Ok(current);
    }

    let memory = state.map(|state| MemoryState {
        stability: state.stability,
        stability_fast: state.stability_fast,
        difficulty: state.difficulty,
    });
    let elapsed = state.map_or(0, |state| (day - state.last_scheduled_day).whole_days());
    let next = model
        .next_states(
            memory,
            retention.value(),
            u32::try_from(elapsed).unwrap_or(u32::MAX),
        )
        .map_err(|_| ScheduleError)?;
    let chosen = match rating {
        Rating::Again => next.again,
        Rating::Hard => next.hard,
        Rating::Good => next.good,
        Rating::Easy => next.easy,
    };
    let interval = (chosen.interval.round() as i64).clamp(1, MAX_INTERVAL_DAYS);
    let scheduled_due_at = day_start(day.saturating_add(Duration::days(interval)));

    Ok(State {
        stability: chosen.memory.stability,
        stability_fast: chosen.memory.stability_fast,
        difficulty: chosen.memory.difficulty,
        due_at: if forgot {
            entry.reviewed_at
        } else {
            scheduled_due_at
        },
        scheduled_due_at,
        last_scheduled_day: day,
        reps: state.map_or(0, |state| state.reps) + 1,
        // A card that was never scheduled cannot be forgotten.
        lapses: state.map_or(0, |state| state.lapses + i32::from(forgot)),
        params_version,
    })
}

#[cfg(test)]
mod tests {
    use time::{Duration, Month, Time};

    use super::*;

    /// An instant of March 2027, in UTC.
    fn at(day: u8, hour: u8, minute: u8) -> OffsetDateTime {
        Date::from_calendar_date(2027, Month::March, day)
            .unwrap()
            .with_time(Time::from_hms(hour, minute, 0).unwrap())
            .assume_utc()
    }

    fn review(op: u128, when: OffsetDateTime, rating: Rating) -> LogEntry {
        LogEntry {
            op_id: Uuid::from_u128(op),
            reviewed_at: when,
            local_date: local_date(when),
            op: Op::Review {
                game: Game::Flashcard,
                rating,
            },
        }
    }

    fn state(log: &[LogEntry]) -> State {
        replay(log).unwrap().unwrap()
    }

    #[test]
    fn f07_r03_only_the_first_review_of_a_day_schedules() {
        let good = review(1, at(10, 1, 0), Rating::Good);
        let again = review(2, at(10, 2, 0), Rating::Again);
        let good_again = review(3, at(10, 3, 0), Rating::Good);

        let first = state(&[good]);
        assert_eq!((first.reps, first.lapses), (1, 0));
        assert_eq!(first.due_at, first.scheduled_due_at);
        assert!(first.due_at > good.reviewed_at);
        assert_eq!(first.params_version, PARAMS_VERSION);

        let forgot = state(&[good, again]);
        assert_eq!(forgot.due_at, again.reviewed_at, "back at once");
        assert_eq!(
            forgot,
            State {
                due_at: again.reviewed_at,
                ..first
            },
            "the schedule, the reps and the lapses are untouched"
        );

        assert_eq!(state(&[good, again, good_again]), first, "the date is back");
    }

    #[test]
    fn f07_r03_a_first_review_of_again_is_due_at_once_and_is_no_lapse() {
        let again = review(1, at(10, 1, 0), Rating::Again);
        let new = state(&[again]);
        assert_eq!((new.reps, new.lapses), (1, 0));
        assert_eq!(new.due_at, again.reviewed_at);
        assert!(new.scheduled_due_at > again.reviewed_at);

        let next_day = review(2, at(11, 1, 0), Rating::Again);
        let later = state(&[again, next_day]);
        assert_eq!((later.reps, later.lapses), (2, 1));
        assert_eq!(later.due_at, next_day.reviewed_at);
    }

    #[test]
    fn f07_r03_a_day_is_local() {
        // 23:30 and 00:30 UTC are both between 6 and 8 in the morning of the same local day.
        assert_eq!(local_date(at(10, 23, 30)), local_date(at(11, 0, 30)));
        // 16:59 and 17:01 UTC are on both sides of local midnight.
        assert_ne!(local_date(at(10, 16, 59)), local_date(at(10, 17, 1)));
        assert_eq!(local_date(at(10, 16, 59)).day(), 10);
        assert_eq!(local_date(at(10, 17, 1)).day(), 11);

        let first = review(1, at(10, 16, 59), Rating::Good);
        let second = review(2, at(10, 17, 1), Rating::Good);
        assert_eq!(state(&[first, second]).reps, 2);
        // The due day starts at local midnight: 17:00 UTC of the day before.
        let due = state(&[first]).due_at;
        assert_eq!((due.hour(), due.minute(), due.second()), (17, 0, 0));
        assert!(due - first.reviewed_at >= Duration::minutes(1));
    }

    #[test]
    fn f07_r09_multiple_choice_never_schedules_easy() {
        for game in [Game::CatchSound, Game::SynonymPairs, Game::CollocationMatch] {
            assert_eq!(effective_rating(game, Rating::Easy), Rating::Good);
        }
        for game in [Game::Flashcard, Game::TypeByEar, Game::PatchSentence] {
            assert_eq!(effective_rating(game, Rating::Easy), Rating::Easy);
        }
        for rating in [Rating::Again, Rating::Hard, Rating::Good] {
            assert_eq!(effective_rating(Game::CatchSound, rating), rating);
        }
    }

    #[test]
    fn f07_r24_a_higher_retention_brings_a_card_back_sooner() {
        let good = review(1, at(10, 1, 0), Rating::Good);
        let usual = state(&[good]);
        let higher = replay_with(&[good], Retention::Higher).unwrap().unwrap();
        assert!(higher.due_at < usual.due_at);
        assert_eq!(higher.stability, usual.stability);
    }

    #[test]
    fn f07_r03_a_log_of_undone_reviews_has_no_state() {
        let good = review(1, at(10, 1, 0), Rating::Good);
        let undo = LogEntry {
            op: Op::Undo {
                undo_op_id: good.op_id,
            },
            ..review(2, at(10, 2, 0), Rating::Good)
        };
        assert_eq!(replay(&[good, undo]).unwrap(), None);
        assert_eq!(replay(&[]).unwrap(), None);
    }
}
