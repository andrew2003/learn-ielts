//! The streak from the days that count (F15-R01, F15-R06). Pure: no database, no clock.

use time::{Date, Duration, OffsetDateTime};

/// Days between two studies are not missed when the second one starts this soon after the first
/// one ended, so a jump across zones costs nothing.
pub const GRACE: Duration = Duration::hours(24);
/// The most days listed in the answer, today included.
pub const DAYS_SHOWN: i64 = 42;

/// A day with enough study, and when its study started and ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CountedDay {
    pub day: Date,
    pub first_at: OffsetDateTime,
    pub last_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayState {
    Studied,
    Missed,
    /// Today, not counted yet.
    Today,
}

impl DayState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Studied => "studied",
            Self::Missed => "missed",
            Self::Today => "today",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Streak {
    pub current: u32,
    pub longest: u32,
    pub days: Vec<(Date, DayState)>,
}

fn joins(earlier: &CountedDay, later: &CountedDay) -> bool {
    earlier.day.next_day() == Some(later.day) || later.first_at - earlier.last_at <= GRACE
}

/// The streak seen on the learner's day `today`; `counted` is ascending by day.
pub fn streak(counted: &[CountedDay], today: Date, now: OffsetDateTime) -> Streak {
    let mut run = 0;
    let mut longest = 0;
    for (index, day) in counted.iter().enumerate() {
        let kept = index > 0 && joins(&counted[index - 1], day);
        run = if kept { run + 1 } else { 1 };
        longest = longest.max(run);
    }
    let alive = counted.last().is_some_and(|last| {
        today
            .previous_day()
            .is_none_or(|yesterday| last.day >= yesterday)
            || now - last.last_at <= GRACE
    });
    Streak {
        current: if alive { run } else { 0 },
        longest,
        days: listed(counted, today, now),
    }
}

/// A day without study that the grace rule excuses is left out of the list.
fn listed(counted: &[CountedDay], today: Date, now: OffsetDateTime) -> Vec<(Date, DayState)> {
    let earliest = today
        .checked_sub(Duration::days(DAYS_SHOWN - 1))
        .unwrap_or(Date::MIN);
    let start = counted
        .first()
        .map_or(today, |first| first.day.clamp(earliest, today));
    let mut days = Vec::new();
    let mut date = Some(start);
    while let Some(day) = date.filter(|day| *day <= today) {
        let after = counted.partition_point(|counted| counted.day < day);
        let studied = counted.get(after).is_some_and(|counted| counted.day == day);
        let excused = after.checked_sub(1).is_some_and(|before| {
            let next_start = counted.get(after).map_or(now, |next| next.first_at);
            next_start - counted[before].last_at <= GRACE
        });
        if studied {
            days.push((day, DayState::Studied));
        } else if day == today {
            days.push((day, DayState::Today));
        } else if !excused {
            days.push((day, DayState::Missed));
        }
        date = day.next_day();
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    use DayState::{Missed, Studied, Today};

    /// Ten minutes of study from 10:00 UTC of a day of December.
    fn day(number: u8) -> CountedDay {
        at(
            number,
            datetime!(2026-12-01 10:00 UTC).replace_day(number).unwrap(),
        )
    }

    fn at(number: u8, first_at: OffsetDateTime) -> CountedDay {
        CountedDay {
            day: date!(2026 - 12 - 01).replace_day(number).unwrap(),
            first_at,
            last_at: first_at + Duration::minutes(10),
        }
    }

    fn seen(counted: &[CountedDay], today: u8) -> (u32, u32) {
        let now = datetime!(2026-12-01 12:00 UTC).replace_day(today).unwrap();
        let found = streak(
            counted,
            date!(2026 - 12 - 01).replace_day(today).unwrap(),
            now,
        );
        (found.current, found.longest)
    }

    #[test]
    fn f15_r01_runs_of_days_table() {
        assert_eq!(seen(&[], 10), (0, 0));
        assert_eq!(seen(&[day(10)], 10), (1, 1));
        assert_eq!(seen(&[day(9)], 10), (1, 1));
        assert_eq!(seen(&[day(8)], 10), (0, 1));
        assert_eq!(seen(&[day(1), day(2), day(3), day(9), day(10)], 10), (2, 3));
        assert_eq!(seen(&[day(1), day(2), day(3)], 10), (0, 3));
        assert_eq!(
            seen(&[day(9), day(11)], 10),
            (1, 1),
            "a day ahead after a move west"
        );
    }

    #[test]
    fn f15_r06_a_gap_of_one_date_is_excused_up_to_24_hours() {
        let first = day(8);
        for (hours, expected) in [(24, (2, 2)), (25, (1, 1))] {
            let later = at(10, first.last_at + Duration::hours(hours));
            assert_eq!(seen(&[first, later], 10), expected, "{hours} h");
        }
    }

    #[test]
    fn f15_r06_the_day_not_studied_yet_after_a_zone_jump_is_not_missed() {
        let last = day(8);
        let today = date!(2026 - 12 - 10);
        let found = streak(&[last], today, last.last_at + Duration::hours(20));
        assert_eq!(found.current, 1);
        assert_eq!(
            found.days,
            [(date!(2026 - 12 - 08), Studied), (today, Today)]
        );
        let found = streak(&[last], today, last.last_at + Duration::hours(30));
        assert_eq!(found.current, 0);
        assert_eq!(
            found.days,
            [
                (date!(2026 - 12 - 08), Studied),
                (date!(2026 - 12 - 09), Missed),
                (today, Today),
            ]
        );
    }

    #[test]
    fn f15_r01_the_list_holds_at_most_42_days() {
        let found = streak(
            &[day(1)],
            date!(2027 - 02 - 01),
            datetime!(2027-02-01 10:00 UTC),
        );
        assert_eq!(found.days.len(), 42);
        assert_eq!(found.days[0], (date!(2026 - 12 - 22), Missed));
    }
}
