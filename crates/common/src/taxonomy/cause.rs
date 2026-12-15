use super::macros::code_enum;
use super::skill::Skill;

code_enum! {
    /// Why an answer was wrong (F09, F03-R03, F04-R02). One list for every skill;
    /// [`Cause::for_skill`] says which ones a skill may use.
    Cause {
        /// Chosen only by the learner. The suggestion rules never produce it.
        Careless => "CARELESS",
        /// Shown as "Other". The learner may choose it; the machine never picks it by itself.
        Other => "OTHER",
        /// Shown as "Needs check": the label that came in was not on the list.
        NeedsCheck => "NEEDS_CHECK",
        Spelling => "SPELLING",
        Trap => "TRAP",
        UnknownWord => "UNKNOWN_WORD",
        NotHeard => "NOT_HEARD",
        TooFast => "TOO_FAST",
        NotInTime => "NOT_IN_TIME",
        TfngConfusion => "TFNG_CONFUSION",
        WrongLocation => "WRONG_LOCATION",
        SentenceStructure => "SENTENCE_STRUCTURE",
        Paraphrase => "PARAPHRASE",
        OffTopic => "OFF_TOPIC",
        Coherence => "COHERENCE",
        Pronunciation => "PRONUNCIATION",
        Hesitation => "HESITATION",
    }
}

const LISTENING: &[Cause] = &[
    Cause::Careless,
    Cause::Other,
    Cause::NeedsCheck,
    Cause::Spelling,
    Cause::Trap,
    Cause::UnknownWord,
    Cause::NotHeard,
    Cause::TooFast,
    Cause::NotInTime,
];
const READING: &[Cause] = &[
    Cause::Careless,
    Cause::Other,
    Cause::NeedsCheck,
    Cause::NotInTime,
    Cause::TfngConfusion,
    Cause::WrongLocation,
    Cause::UnknownWord,
    Cause::SentenceStructure,
    Cause::Paraphrase,
    Cause::Spelling,
];
const WRITING: &[Cause] = &[
    Cause::Careless,
    Cause::Other,
    Cause::NeedsCheck,
    Cause::OffTopic,
    Cause::Coherence,
];
const SPEAKING: &[Cause] = &[
    Cause::Careless,
    Cause::Other,
    Cause::NeedsCheck,
    Cause::Pronunciation,
    Cause::Hesitation,
];

impl Cause {
    /// The causes a skill may use, the shared ones included.
    pub fn for_skill(skill: Skill) -> &'static [Cause] {
        match skill {
            Skill::Listening => LISTENING,
            Skill::Reading => READING,
            Skill::Writing => WRITING,
            Skill::Speaking => SPEAKING,
        }
    }
}
