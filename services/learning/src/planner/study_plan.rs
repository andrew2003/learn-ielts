//! How many sessions a week and how many minutes each (F10-R12): the plan the learner saved,
//! else what they chose in their profile, else a suggestion from the declared bands. Pure. No
//! text of a reason or a warning promises a band.

use time::Date;

use super::Reason;
use crate::identity::Bands;

/// Below this band the first weeks build the basics.
pub const FOUNDATION_BAND: f32 = 4.0;
/// How long those first weeks last, counted from the first study day.
pub const FOUNDATION_DAYS: i64 = 28;
/// An exam at most this many days away adds a session a week.
pub const EXAM_SOON_DAYS: i64 = 29;
/// A target further above the current band than this is warned about.
pub const FAR_GAP: f32 = 1.5;
pub const MAX_SESSIONS_PER_WEEK: i32 = 14;

/// `(sessions per week, minutes)` when there is not enough to go on, or for the basics.
const START: (i32, i32) = (5, 20);
const SMALL_GAP: f32 = 0.5;
const MEDIUM_GAP: f32 = 1.0;
const SMALL_GAP_PLAN: (i32, i32) = (4, 30);
const MEDIUM_GAP_PLAN: (i32, i32) = (5, 30);
const LARGE_GAP_PLAN: (i32, i32) = (6, 45);

/// A plan the learner saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedPlan {
    pub sessions_per_week: i32,
    pub minutes: i32,
    pub target_date: Option<Date>,
}

/// What the plan is made from.
#[derive(Debug, Clone)]
pub struct StudyInput {
    pub saved: Option<SavedPlan>,
    /// Days a week and minutes of the profile, only when the learner chose them.
    pub chosen_sessions: Option<i32>,
    pub chosen_minutes: Option<i32>,
    pub current: Bands,
    pub target: Bands,
    pub exam_date: Option<Date>,
    /// The learner's local day.
    pub today: Date,
    pub first_study_date: Option<Date>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    User,
    Suggested,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Suggested => "suggested",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudyPlan {
    pub sessions_per_week: i32,
    pub minutes: i32,
    pub target_date: Option<Date>,
    pub source: Source,
    pub reasons: Vec<Reason>,
    pub warnings: Vec<Reason>,
}

struct Suggestion {
    sessions_per_week: i32,
    minutes: i32,
    reason: Reason,
}

/// The overall band, else the Listening one.
fn band_of(bands: Bands) -> Option<f32> {
    bands.overall.or(bands.listening)
}

fn gap_of(input: &StudyInput) -> Option<f32> {
    Some(band_of(input.target)? - band_of(input.current)?)
}

fn suggestion(input: &StudyInput) -> Suggestion {
    let studied_days = input
        .first_study_date
        .map_or(0, |first| (input.today - first).whole_days());
    let basics = band_of(input.current).is_some_and(|band| band < FOUNDATION_BAND)
        && studied_days < FOUNDATION_DAYS;
    let ((sessions_per_week, minutes), reason) = match gap_of(input) {
        _ if basics => (START, Reason::below_band_4()),
        None => (START, Reason::no_bands()),
        Some(gap) => {
            let plan = if gap <= SMALL_GAP {
                SMALL_GAP_PLAN
            } else if gap <= MEDIUM_GAP {
                MEDIUM_GAP_PLAN
            } else {
                LARGE_GAP_PLAN
            };
            let from_listening = input.current.overall.is_none() && input.target.overall.is_none();
            (
                plan,
                Reason::gap_to_target(from_listening.then_some("listening")),
            )
        }
    };
    Suggestion {
        sessions_per_week,
        minutes,
        reason,
    }
}

/// The plan in force.
pub fn effective(input: &StudyInput) -> StudyPlan {
    let warnings = if gap_of(input).is_some_and(|gap| gap > FAR_GAP) {
        vec![Reason::target_far()]
    } else {
        Vec::new()
    };
    let exam_date = input.exam_date.filter(|date| *date >= input.today);
    if let Some(saved) = input.saved {
        return StudyPlan {
            sessions_per_week: saved.sessions_per_week,
            minutes: saved.minutes,
            target_date: saved.target_date.or(exam_date),
            source: Source::User,
            reasons: Vec::new(),
            warnings,
        };
    }
    let mut suggested = suggestion(input);
    let mut reasons = vec![suggested.reason];
    let exam_in = exam_date.map(|date| (date - input.today).whole_days());
    if let Some(days) = exam_in.filter(|days| *days <= EXAM_SOON_DAYS)
        && input.chosen_sessions.is_none()
    {
        suggested.sessions_per_week = (suggested.sessions_per_week + 1).min(MAX_SESSIONS_PER_WEEK);
        reasons.push(Reason::exam_soon(days));
    }
    let source = if input.chosen_sessions.is_some() && input.chosen_minutes.is_some() {
        reasons.clear();
        Source::User
    } else {
        Source::Suggested
    };
    StudyPlan {
        sessions_per_week: input.chosen_sessions.unwrap_or(suggested.sessions_per_week),
        minutes: input.chosen_minutes.unwrap_or(suggested.minutes),
        target_date: exam_date,
        source,
        reasons,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use time::macros::date;

    use super::*;

    const TODAY: Date = date!(2027 - 03 - 10);

    fn input(current: Option<f32>, target: Option<f32>) -> StudyInput {
        let overall = |band| Bands {
            overall: band,
            listening: None,
        };
        StudyInput {
            saved: None,
            chosen_sessions: None,
            chosen_minutes: None,
            current: overall(current),
            target: overall(target),
            exam_date: None,
            today: TODAY,
            first_study_date: None,
        }
    }

    fn codes(reasons: &[Reason]) -> Vec<&'static str> {
        reasons.iter().map(|reason| reason.code).collect()
    }

    fn check(input: &StudyInput, shape: (i32, i32), reasons: &[&str], warnings: &[&str]) {
        let plan = effective(input);
        assert_eq!((plan.sessions_per_week, plan.minutes), shape, "{input:?}");
        assert_eq!(codes(&plan.reasons), reasons, "{input:?}");
        assert_eq!(codes(&plan.warnings), warnings, "{input:?}");
        assert_eq!(plan.source, Source::Suggested, "{input:?}");
        assert!(
            plan.reasons
                .iter()
                .chain(&plan.warnings)
                .all(Reason::is_complete)
        );
    }

    #[test]
    fn f10_r12_each_gap_row_gives_its_plan() {
        let gap = ["GAP_TO_TARGET"];
        let none: [&str; 0] = [];
        check(&input(Some(6.0), Some(5.0)), (4, 30), &gap, &none);
        check(&input(Some(5.0), Some(5.0)), (4, 30), &gap, &none);
        check(&input(Some(5.0), Some(5.5)), (4, 30), &gap, &none);
        check(&input(Some(5.0), Some(6.0)), (5, 30), &gap, &none);
        check(&input(Some(5.0), Some(6.5)), (6, 45), &gap, &none);
        check(&input(Some(5.0), Some(7.0)), (6, 45), &gap, &["TARGET_FAR"]);
        for (current, target) in [(None, Some(6.0)), (Some(5.0), None), (None, None)] {
            check(&input(current, target), (5, 20), &["NO_BANDS"], &none);
        }

        let mut low = input(Some(3.5), Some(5.0));
        for days in [0, 27] {
            low.first_study_date = Some(TODAY - Duration::days(days));
            check(&low, (5, 20), &["BELOW_BAND_4"], &none);
        }
        low.first_study_date = None;
        check(&low, (5, 20), &["BELOW_BAND_4"], &none);
        low.first_study_date = Some(TODAY - Duration::days(28));
        check(&low, (6, 45), &gap, &none);
        check(&input(Some(3.5), None), (5, 20), &["BELOW_BAND_4"], &none);
        check(&input(Some(4.0), Some(4.5)), (4, 30), &gap, &none);

        let mut exam = input(Some(5.0), Some(6.0));
        for days in [0, 29] {
            exam.exam_date = Some(TODAY + Duration::days(days));
            check(&exam, (6, 30), &["GAP_TO_TARGET", "EXAM_SOON"], &none);
            assert_eq!(effective(&exam).reasons[1].days, Some(days));
        }
        for days in [-1, 30] {
            exam.exam_date = Some(TODAY + Duration::days(days));
            check(&exam, (5, 30), &gap, &none);
        }
    }

    #[test]
    fn f10_r12_a_chosen_value_and_a_saved_plan_win() {
        let mut given = input(Some(5.0), Some(7.0));
        given.exam_date = Some(TODAY + Duration::days(5));
        given.chosen_sessions = Some(2);
        let plan = effective(&given);
        assert_eq!((plan.sessions_per_week, plan.minutes), (2, 45));
        assert_eq!(codes(&plan.reasons), ["GAP_TO_TARGET"]);
        assert_eq!(plan.source, Source::Suggested);

        given.chosen_minutes = Some(15);
        let plan = effective(&given);
        assert_eq!((plan.sessions_per_week, plan.minutes), (2, 15));
        assert!(plan.reasons.is_empty());
        assert_eq!(codes(&plan.warnings), ["TARGET_FAR"]);
        assert_eq!(plan.source, Source::User);
        assert_eq!(plan.target_date, given.exam_date);

        given.saved = Some(SavedPlan {
            sessions_per_week: 14,
            minutes: 240,
            target_date: Some(TODAY - Duration::days(3)),
        });
        let plan = effective(&given);
        assert_eq!((plan.sessions_per_week, plan.minutes), (14, 240));
        assert!(plan.reasons.is_empty());
        assert_eq!(codes(&plan.warnings), ["TARGET_FAR"]);
        assert_eq!(plan.target_date, Some(TODAY - Duration::days(3)));
    }
}
