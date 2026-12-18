//! The plain words of the grammar store: states, kinds and mastery levels. No SQL, no clock.

pub mod exercise_hash;
pub mod lesson_file;
pub mod line_map;
pub mod loader;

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

#[cfg(test)]
mod tests {
    use super::*;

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
