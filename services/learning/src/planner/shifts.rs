//! The shift table of F10-R02: how the minutes of a day are shared. The minutes of each block
//! are constants; the rules that choose and fit the items are in `rules`.
//!
//! How to add a shift: add a row to [`SHIFTS`] (in order of `up_to`), give its blocks, and add a
//! case to the unit test of the table. No other file lists shifts.

use super::Kind;

/// One shift. Blocks that are `0` are not in the shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shift {
    pub name: &'static str,
    /// The largest day (in minutes) this shift is for.
    pub up_to: u32,
    /// Review: words and grammar reviews together.
    pub review: u32,
    /// One grammar lesson.
    pub grammar: u32,
    /// Listening, as one item: the weak-skill block, the block of the other skill and the second
    /// block of the longest shift together. Listening is the only skill with items in M1.
    pub listening: u32,
    /// One block that fixes a repeated mistake from the error log.
    pub error_fix: u32,
}

/// 10: review 5 and grammar 10 (every third study day listening 10 instead of grammar).
/// 20: review 5 and listening 15.
/// 45: review 10, weak skill 20, grammar 10, other 5 (listening 20 + 5).
/// 90: the 45 shift, a second listening block of 20 and an error-fix block of 15. M1 has no
/// timed exam part and no Writing, so the extra goes to listening and the error log.
pub const SHIFTS: [Shift; 4] = [
    Shift {
        name: "10",
        up_to: 15,
        review: 5,
        grammar: 10,
        listening: 0,
        error_fix: 0,
    },
    Shift {
        name: "20",
        up_to: 35,
        review: 5,
        grammar: 0,
        listening: 15,
        error_fix: 0,
    },
    Shift {
        name: "45",
        up_to: 70,
        review: 10,
        grammar: 10,
        listening: 25,
        error_fix: 0,
    },
    Shift {
        name: "90",
        up_to: u32::MAX,
        review: 10,
        grammar: 10,
        listening: 45,
        error_fix: 15,
    },
];

/// The listening item that takes the place of grammar in the "10" shift.
pub const SWAP_LISTENING_MINUTES: u32 = 10;
/// Minutes of one review item.
pub const REVIEW_UNIT: u32 = 5;
/// A lesson is never made shorter than this.
pub const MIN_LESSON_MINUTES: u32 = 8;
/// Any other item is never made shorter than this (a review item may go down to one).
pub const MIN_ITEM_MINUTES: u32 = 5;
/// The most review minutes in a light session.
pub const LIGHT_REVIEW_MINUTES: u32 = 10;
/// The easy item of a light session.
pub const LIGHT_ITEM_MINUTES: u32 = 10;

/// The shift of a day of this many minutes.
pub fn shift_for(minutes: u32) -> &'static Shift {
    SHIFTS
        .iter()
        .find(|shift| minutes <= shift.up_to)
        .unwrap_or(&SHIFTS[SHIFTS.len() - 1])
}

/// How long an item added by the learner lasts when they give no time.
pub fn default_minutes(kind: Kind) -> u32 {
    match kind {
        Kind::VocabReview | Kind::GrammarReview => REVIEW_UNIT,
        Kind::GrammarLesson => 10,
        Kind::ErrorFix | Kind::ListeningGuided | Kind::ListeningExercise => 15,
    }
}

/// The shortest an item of this kind is made.
pub fn floor_of(kind: Kind) -> u32 {
    match kind {
        Kind::VocabReview | Kind::GrammarReview => 1,
        Kind::GrammarLesson => MIN_LESSON_MINUTES,
        _ => MIN_ITEM_MINUTES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f10_r02_the_shift_is_chosen_by_the_minutes_of_the_day() {
        let names: Vec<(u32, &str)> = [5, 10, 15, 16, 20, 35, 36, 45, 70, 71, 90, 240]
            .iter()
            .map(|minutes| (*minutes, shift_for(*minutes).name))
            .collect();
        assert_eq!(
            names,
            [
                (5, "10"),
                (10, "10"),
                (15, "10"),
                (16, "20"),
                (20, "20"),
                (35, "20"),
                (36, "45"),
                (45, "45"),
                (70, "45"),
                (71, "90"),
                (90, "90"),
                (240, "90")
            ]
        );
    }

    #[test]
    fn f10_r02_the_blocks_of_each_shift_add_up_to_the_table() {
        let total =
            |shift: &Shift| shift.review + shift.grammar + shift.listening + shift.error_fix;
        assert_eq!(total(&SHIFTS[0]), 15);
        assert_eq!(total(&SHIFTS[1]), 20);
        assert_eq!(total(&SHIFTS[2]), 45);
        assert_eq!(total(&SHIFTS[3]), 80);
    }
}
