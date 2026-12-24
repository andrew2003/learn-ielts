//! The rules of study reminders (F15-R01, R03, R05). Pure: no database, no clock. Dates and
//! times are the learner's local ones.

use time::macros::time;
use time::{Date, Duration, Time};

/// The first reminder when the learner chose no time.
pub const DEFAULT_REMINDER: Time = time!(20:00);
/// When a streak about to be lost is told.
pub const LAST_CALL: Time = time!(21:30);
/// Only a first reminder earlier than this gets a second one.
pub const LAST_CALL_AFTER_REMINDER_BEFORE: Time = time!(21:00);
/// A slot further in the past than this was missed (the service was down) and is skipped.
pub const LATE_AT_MOST: Duration = Duration::hours(2);
pub const DAILY_STUDY_LIMIT: i64 = 2;
/// After this long without opening a notification, only one reminder every second day.
pub const UNOPENED_AFTER: Duration = Duration::days(7);
/// After this many days without study: one comeback notice, then silence.
pub const IDLE_DAYS: i64 = 14;
pub const STREAK_MINUTES: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Reminder,
    LastCall,
}

impl Slot {
    pub const fn number(self) -> u8 {
        match self {
            Self::Reminder => 1,
            Self::LastCall => 2,
        }
    }
}

/// The times of one day at which a learner is looked at.
pub fn slots(reminder: Time) -> Vec<(Slot, Time)> {
    let mut slots = vec![(Slot::Reminder, reminder)];
    if reminder < LAST_CALL_AFTER_REMINDER_BEFORE {
        slots.push((Slot::LastCall, LAST_CALL));
    }
    slots
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    pub start: Time,
    pub end: Time,
}

impl Quiet {
    pub const DEFAULT: Self = Self {
        start: time!(22:00),
        end: time!(07:00),
    };

    /// Whether nothing may be sent at this time. The hours may wrap midnight; equal ends mean
    /// no quiet hours.
    pub fn holds(&self, at: Time) -> bool {
        if self.start <= self.end {
            self.start <= at && at < self.end
        } else {
            at >= self.start || at < self.end
        }
    }

    /// The day on which the quiet hours that hold `at` of `date` end.
    pub fn ends_on(&self, date: Date, at: Time) -> Date {
        if at < self.end {
            date
        } else {
            date.next_day().unwrap_or(date)
        }
    }
}

/// What is known about the learner when a slot comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    /// Days since the last study, or since the learner was first seen.
    pub idle_days: i64,
    /// Notifications have gone unopened for [`UNOPENED_AFTER`].
    pub unopened: bool,
    pub sent_yesterday: bool,
    pub streak: u32,
    pub today_counted: bool,
    pub due_words: u32,
    /// The slot or the present moment falls in the quiet hours.
    pub quiet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    ReviewDue,
    StudyReminder,
    StreakAtRisk,
    Comeback,
}

/// The one notice of a slot, if any.
pub fn choose(slot: Slot, facts: &Facts) -> Option<Choice> {
    if facts.idle_days >= IDLE_DAYS {
        return (slot == Slot::Reminder).then_some(Choice::Comeback);
    }
    match slot {
        Slot::Reminder if facts.today_counted => None,
        Slot::Reminder if facts.unopened && facts.sent_yesterday => None,
        Slot::Reminder if facts.due_words > 0 => Some(Choice::ReviewDue),
        Slot::Reminder => Some(Choice::StudyReminder),
        Slot::LastCall => {
            let at_risk = facts.streak >= 1 && !facts.today_counted;
            (at_risk && !facts.unopened && !facts.quiet).then_some(Choice::StreakAtRisk)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Send,
    /// Wait for the end of the quiet hours.
    Wait,
    Cancel,
}

/// A notification that is due now.
#[derive(Debug, Clone, Copy)]
pub struct Due {
    pub study: bool,
    pub account: bool,
    /// A streak warning: only of use on the evening it speaks about.
    pub last_call: bool,
    pub switched_off: bool,
    pub quiet_now: bool,
    pub today_counted: bool,
    pub study_sent_today: i64,
}

pub fn verdict(due: &Due) -> Verdict {
    if due.study && (due.today_counted || (due.quiet_now && due.last_call)) {
        Verdict::Cancel
    } else if due.quiet_now && !due.account {
        Verdict::Wait
    } else if (due.switched_off && !due.account)
        || (due.study && due.study_sent_today >= DAILY_STUDY_LIMIT)
    {
        Verdict::Cancel
    } else {
        Verdict::Send
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn f15_r03_quiet_hours_table() {
        let night = Quiet::DEFAULT;
        for (at, held) in [
            (time!(21:59), false),
            (time!(22:00), true),
            (time!(0:00), true),
            (time!(6:59), true),
            (time!(7:00), false),
        ] {
            assert_eq!(night.holds(at), held, "{at}");
        }
        let day = date!(2026 - 12 - 31);
        assert_eq!(night.ends_on(day, time!(23:00)), date!(2027 - 01 - 01));
        assert_eq!(night.ends_on(day, time!(3:00)), day);
        let noon = Quiet {
            start: time!(12:00),
            end: time!(13:00),
        };
        assert!(noon.holds(time!(12:30)) && !noon.holds(time!(13:00)));
        assert_eq!(noon.ends_on(day, time!(12:30)), day);
        let none = Quiet {
            start: time!(7:00),
            end: time!(7:00),
        };
        assert!(!none.holds(time!(7:00)) && !none.holds(time!(23:00)));
    }

    #[test]
    fn f15_r01_a_second_slot_only_after_an_early_reminder() {
        assert_eq!(
            slots(time!(20:00)),
            [(Slot::Reminder, time!(20:00)), (Slot::LastCall, LAST_CALL)]
        );
        assert_eq!(slots(time!(21:00)), [(Slot::Reminder, time!(21:00))]);
    }

    #[test]
    fn f15_r05_choice_table() {
        let facts = Facts {
            streak: 3,
            ..Facts::default()
        };
        assert_eq!(choose(Slot::Reminder, &facts), Some(Choice::StudyReminder));
        assert_eq!(choose(Slot::LastCall, &facts), Some(Choice::StreakAtRisk));
        let words = Facts {
            due_words: 4,
            ..facts
        };
        assert_eq!(choose(Slot::Reminder, &words), Some(Choice::ReviewDue));
        let studied = Facts {
            today_counted: true,
            ..words
        };
        assert_eq!(choose(Slot::Reminder, &studied), None);
        for none in [
            Facts { streak: 0, ..facts },
            Facts {
                today_counted: true,
                ..facts
            },
            Facts {
                quiet: true,
                ..facts
            },
            Facts {
                unopened: true,
                ..facts
            },
        ] {
            assert_eq!(choose(Slot::LastCall, &none), None, "{none:?}");
        }
        let unopened = Facts {
            unopened: true,
            ..facts
        };
        assert_eq!(
            choose(Slot::Reminder, &unopened),
            Some(Choice::StudyReminder)
        );
        let just_sent = Facts {
            sent_yesterday: true,
            ..unopened
        };
        assert_eq!(choose(Slot::Reminder, &just_sent), None);
        let idle = Facts {
            idle_days: 14,
            ..just_sent
        };
        assert_eq!(choose(Slot::Reminder, &idle), Some(Choice::Comeback));
        assert_eq!(choose(Slot::LastCall, &idle), None);
    }

    #[test]
    fn f15_r03_delivery_table() {
        let due = Due {
            study: true,
            account: false,
            last_call: false,
            switched_off: false,
            quiet_now: false,
            today_counted: false,
            study_sent_today: 1,
        };
        assert_eq!(verdict(&due), Verdict::Send);
        let third = Due {
            study_sent_today: 2,
            ..due
        };
        assert_eq!(verdict(&third), Verdict::Cancel);
        let studied = Due {
            today_counted: true,
            ..due
        };
        assert_eq!(verdict(&studied), Verdict::Cancel);
        let content = Due {
            study: false,
            ..studied
        };
        assert_eq!(verdict(&content), Verdict::Send);
        let night = Due {
            quiet_now: true,
            ..due
        };
        assert_eq!(verdict(&night), Verdict::Wait);
        let late_warning = Due {
            last_call: true,
            ..night
        };
        assert_eq!(verdict(&late_warning), Verdict::Cancel);
        let warning = Due {
            last_call: true,
            ..due
        };
        assert_eq!(verdict(&warning), Verdict::Send);
        let studied_at_night = Due {
            today_counted: true,
            ..night
        };
        assert_eq!(verdict(&studied_at_night), Verdict::Cancel);
        let account = Due {
            study: false,
            account: true,
            switched_off: true,
            ..night
        };
        assert_eq!(verdict(&account), Verdict::Send);
    }
}
