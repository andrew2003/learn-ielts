//! The plain words of the grammar store: states, kinds and mastery levels. No SQL, no clock.

pub mod exercise_hash;
pub mod feedback;
pub mod grade;
pub mod lesson_file;
pub mod line_map;
pub mod loader;
pub mod mastery;
pub mod order;
pub mod pick;
pub mod placement;
pub mod search;
pub mod today;

macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

text_enum! {
    /// Where a lesson version is on its way to the learner. Only `Published` is ever shown.
    LessonState {
        Draft => "draft",
        Checked => "checked",
        Published => "published",
        Retired => "retired",
    }
}

impl LessonState {
    fn rank(self) -> u8 {
        match self {
            Self::Draft => 0,
            Self::Checked => 1,
            Self::Published => 2,
            Self::Retired => 3,
        }
    }

    /// One step forward, or out of the way (`Retired`) from `Draft` or `Checked`.
    pub fn can_move_to(self, to: Self) -> bool {
        match to {
            Self::Retired => self != Self::Retired,
            _ => to.rank() == self.rank() + 1,
        }
    }
}

text_enum! {
    ExerciseKind {
        ChooseAnswer => "choose_answer",
        FillBlank => "fill_blank",
        VerbForm => "verb_form",
        FixError => "fix_error",
        Reorder => "reorder",
        Combine => "combine",
        Rewrite => "rewrite",
        OwnSentence => "own_sentence",
    }
}

text_enum! {
    /// `Held` waits for review; `Hidden` was taken out after a report.
    ExerciseState {
        Active => "active",
        Held => "held",
        Hidden => "hidden",
        Retired => "retired",
    }
}

text_enum! {
    Origin {
        AiChecked => "ai_checked",
        AiGenerated => "ai_generated",
        TeacherReviewed => "teacher_reviewed",
    }
}

text_enum! {
    /// A topic with no mastery row is "not started".
    Mastery {
        Learning => "learning",
        GoodAtExercises => "good_at_exercises",
        Usable => "usable",
    }
}

text_enum! {
    /// The kinds of session. A game is a round of one kind of exercise (F08-R09).
    SessionMode {
        Lesson => "lesson",
        Review => "review",
        GameFixError => "game_fix_error",
        GameReorder => "game_reorder",
    }
}

text_enum! {
    LessonStep {
        Examples => "examples",
        Rule => "rule",
        Practice => "practice",
        Use => "use",
        WrapUp => "wrap_up",
    }
}

impl SessionMode {
    /// The steps of the mode, in order.
    pub fn steps(self) -> &'static [LessonStep] {
        match self {
            Self::Lesson => &[
                LessonStep::Examples,
                LessonStep::Rule,
                LessonStep::Practice,
                LessonStep::Use,
                LessonStep::WrapUp,
            ],
            Self::Review => &[LessonStep::Practice, LessonStep::WrapUp],
            Self::GameFixError | Self::GameReorder => &[LessonStep::Practice],
        }
    }

    /// The one kind of exercise a game asks; `None` for a lesson or a review.
    pub fn game_kind(self) -> Option<ExerciseKind> {
        match self {
            Self::GameFixError => Some(ExerciseKind::FixError),
            Self::GameReorder => Some(ExerciseKind::Reorder),
            Self::Lesson | Self::Review => None,
        }
    }

    pub fn first_step(self) -> LessonStep {
        self.steps()[0]
    }

    /// Steps move forward one at a time and back to any earlier one. A step the mode does not
    /// have is never a place to move to, and a game has no steps to move between.
    pub fn can_move(self, from: LessonStep, to: LessonStep) -> bool {
        if self.game_kind().is_some() {
            return false;
        }
        let steps = self.steps();
        let (Some(here), Some(there)) = (
            steps.iter().position(|step| *step == from),
            steps.iter().position(|step| *step == to),
        ) else {
            return false;
        };
        there <= here + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_r01_steps_move_one_forward_or_any_back() {
        use LessonStep::*;
        let lesson = SessionMode::Lesson;
        assert!(lesson.can_move(Examples, Rule));
        assert!(lesson.can_move(Rule, Rule));
        assert!(lesson.can_move(WrapUp, Examples));
        assert!(!lesson.can_move(Examples, Practice));
        assert!(!lesson.can_move(Rule, WrapUp));
        let review = SessionMode::Review;
        assert_eq!(review.first_step(), Practice);
        assert!(review.can_move(Practice, WrapUp));
        assert!(review.can_move(WrapUp, Practice));
        assert!(!review.can_move(Practice, Use));
        assert!(!review.can_move(Practice, Examples));
    }

    #[test]
    fn f08_r09_a_game_asks_one_kind_and_never_moves() {
        use LessonStep::*;
        assert_eq!(SessionMode::Lesson.game_kind(), None);
        assert_eq!(SessionMode::Review.game_kind(), None);
        for (mode, kind) in [
            (SessionMode::GameFixError, ExerciseKind::FixError),
            (SessionMode::GameReorder, ExerciseKind::Reorder),
        ] {
            assert_eq!(mode.game_kind(), Some(kind));
            assert_eq!(mode.first_step(), Practice);
            assert!(!mode.can_move(Practice, Practice));
            assert!(!mode.can_move(Practice, WrapUp));
        }
    }

    #[test]
    fn lesson_states_only_move_forward() {
        use LessonState::*;
        assert!(Draft.can_move_to(Checked));
        assert!(Checked.can_move_to(Published));
        assert!(Published.can_move_to(Retired));
        assert!(Draft.can_move_to(Retired));
        assert!(!Draft.can_move_to(Published));
        assert!(!Published.can_move_to(Checked));
        assert!(!Retired.can_move_to(Published));
        assert!(!Retired.can_move_to(Retired));
        assert!(!Checked.can_move_to(Draft));
    }

    #[test]
    fn words_round_trip() {
        for text in ["draft", "checked", "published", "retired"] {
            assert_eq!(
                LessonState::parse(text).map(LessonState::as_str),
                Some(text)
            );
        }
        assert_eq!(Mastery::parse("not_started"), None);
        assert_eq!(
            ExerciseKind::parse("own_sentence"),
            Some(ExerciseKind::OwnSentence)
        );
    }
}
