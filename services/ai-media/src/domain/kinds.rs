//! The kinds of job the service accepts. Later slices add values.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    File,
    Compute,
    Llm,
    Stt,
    Tts,
}

impl Capability {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Compute => "compute",
            Self::Llm => "llm",
            Self::Stt => "stt",
            Self::Tts => "tts",
        }
    }

    /// Only these need an AI profile.
    pub const fn needs_profile(self) -> bool {
        matches!(self, Self::Llm | Self::Stt | Self::Tts)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Priority {
    Now,
    Minutes,
    Night,
}

impl Priority {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "now" => Some(Self::Now),
            "minutes" => Some(Self::Minutes),
            "night" => Some(Self::Night),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Minutes => "minutes",
            Self::Night => "night",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindInfo {
    pub name: &'static str,
    pub capability: Capability,
    pub default_priority: Priority,
}

pub const KINDS: [KindInfo; 18] = [
    KindInfo {
        name: "import.page_split",
        capability: Capability::File,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "import.align",
        capability: Capability::Compute,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "import.detect_tests",
        capability: Capability::Llm,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "import.page_roles",
        capability: Capability::Llm,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "import.ocr",
        capability: Capability::Llm,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "import.transcript",
        capability: Capability::Llm,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "import.trap_mark",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "import.answer_suggest",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "import.classify",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "translate.sentences",
        capability: Capability::Llm,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "listening.compose",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "vocab.autofill",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "vocab.collocations",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "vocab.sentence_check",
        capability: Capability::Llm,
        default_priority: Priority::Minutes,
    },
    KindInfo {
        name: "grammar.exercises",
        capability: Capability::Llm,
        default_priority: Priority::Night,
    },
    KindInfo {
        name: "grammar.feedback",
        capability: Capability::Llm,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "tts.synthesize",
        capability: Capability::Tts,
        default_priority: Priority::Now,
    },
    KindInfo {
        name: "stt.words",
        capability: Capability::Stt,
        default_priority: Priority::Now,
    },
];

/// Whether a job of `kind` may be asked for with `priority`. Exercises are written for later, so
/// they never take the place of a job a learner is waiting for.
pub fn priority_allowed(kind: &str, priority: Priority) -> bool {
    kind != "grammar.exercises" || priority != Priority::Now
}

pub fn kind_info(name: &str) -> Option<&'static KindInfo> {
    KINDS.iter().find(|kind| kind.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_one_kinds_have_the_documented_capabilities() {
        let capability = |name| kind_info(name).map(|kind| kind.capability);
        assert_eq!(capability("import.page_split"), Some(Capability::File));
        assert_eq!(capability("import.align"), Some(Capability::Compute));
        assert_eq!(capability("import.ocr"), Some(Capability::Llm));
        assert_eq!(capability("stt.words"), Some(Capability::Stt));
        assert_eq!(capability("import.trap_mark"), Some(Capability::Llm));
        assert_eq!(capability("import.answer_suggest"), Some(Capability::Llm));
        assert_eq!(capability("tts.synthesize"), Some(Capability::Tts));
        assert_eq!(capability("import.classify"), Some(Capability::Llm));
        assert_eq!(capability("translate.sentences"), Some(Capability::Llm));
        assert_eq!(capability("listening.compose"), Some(Capability::Llm));
        assert_eq!(capability("grammar.exercises"), Some(Capability::Llm));
        assert_eq!(capability("grammar.feedback"), Some(Capability::Llm));
        assert_eq!(capability("grade.writing"), None);
    }

    #[test]
    fn priorities_order_now_before_minutes_before_night() {
        assert!(Priority::Now < Priority::Minutes && Priority::Minutes < Priority::Night);
        for priority in [Priority::Now, Priority::Minutes, Priority::Night] {
            assert_eq!(Priority::parse(priority.as_str()), Some(priority));
        }
    }
}
