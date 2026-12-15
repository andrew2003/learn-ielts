use serde::{Serialize, Serializer};

use super::skill::Skill;

macro_rules! question_types {
    ($($variant:ident => ($skill:ident, $slug:literal)),+ $(,)?) => {
        /// What a question asks for. The slug is lower case; the same slug may exist in two
        /// skills (`multiple_choice`), so a type is always read together with its skill.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum QuestionType {
            $($variant),+
        }

        impl QuestionType {
            /// Every type, grouped by skill in the order the lists are shown.
            pub const ALL: &'static [QuestionType] = &[$(QuestionType::$variant),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(QuestionType::$variant => $slug),+
                }
            }

            /// A type belongs to exactly one skill.
            pub const fn skill(self) -> Skill {
                match self {
                    $(QuestionType::$variant => Skill::$skill),+
                }
            }
        }
    };
}

question_types! {
    ListeningFormCompletion => (Listening, "form_completion"),
    ListeningNoteCompletion => (Listening, "note_completion"),
    ListeningTableCompletion => (Listening, "table_completion"),
    ListeningSentenceCompletion => (Listening, "sentence_completion"),
    ListeningMultipleChoice => (Listening, "multiple_choice"),
    ListeningMultipleChoiceMany => (Listening, "multiple_choice_many"),
    ListeningMatching => (Listening, "matching"),
    ListeningMapLabelling => (Listening, "map_labelling"),
    ListeningDiagramLabelling => (Listening, "diagram_labelling"),
    ListeningShortAnswer => (Listening, "short_answer"),
    ReadingMultipleChoice => (Reading, "multiple_choice"),
    ReadingTrueFalseNotGiven => (Reading, "true_false_not_given"),
    ReadingYesNoNotGiven => (Reading, "yes_no_not_given"),
    ReadingMatchingHeadings => (Reading, "matching_headings"),
    ReadingMatchingInformation => (Reading, "matching_information"),
    ReadingMatchingFeatures => (Reading, "matching_features"),
    ReadingMatchingSentenceEndings => (Reading, "matching_sentence_endings"),
    ReadingCompletion => (Reading, "completion"),
    ReadingShortAnswer => (Reading, "short_answer"),
    WritingLineGraph => (Writing, "line_graph"),
    WritingBarChart => (Writing, "bar_chart"),
    WritingPieChart => (Writing, "pie_chart"),
    WritingTable => (Writing, "table"),
    WritingMap => (Writing, "map"),
    WritingProcess => (Writing, "process"),
    WritingMixed => (Writing, "mixed"),
    WritingAgreeDisagree => (Writing, "agree_disagree"),
    WritingTwoViews => (Writing, "two_views"),
    WritingAdvantagesDisadvantages => (Writing, "advantages_disadvantages"),
    WritingCausesSolutions => (Writing, "causes_solutions"),
    WritingTwoPartQuestion => (Writing, "two_part_question"),
    SpeakingPart1Familiar => (Speaking, "part1_familiar"),
    SpeakingPart2Person => (Speaking, "part2_person"),
    SpeakingPart2Place => (Speaking, "part2_place"),
    SpeakingPart2Object => (Speaking, "part2_object"),
    SpeakingPart2Event => (Speaking, "part2_event"),
    SpeakingPart3Opinion => (Speaking, "part3_opinion"),
    SpeakingPart3Comparison => (Speaking, "part3_comparison"),
    SpeakingPart3Causes => (Speaking, "part3_causes"),
    SpeakingPart3Prediction => (Speaking, "part3_prediction"),
}

impl QuestionType {
    /// The types of one skill, in list order.
    pub fn for_skill(skill: Skill) -> impl Iterator<Item = QuestionType> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |kind| kind.skill() == skill)
    }

    /// Exact slug of a type of this skill.
    pub fn parse(skill: Skill, slug: &str) -> Option<Self> {
        Self::for_skill(skill).find(|kind| kind.as_str() == slug)
    }
}

/// Serialised as the slug. There is no `Deserialize`: the slug alone does not say the skill.
impl Serialize for QuestionType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
