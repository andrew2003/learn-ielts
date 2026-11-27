//! The kinds of job slice 1 accepts. Later slices add values.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    File,
    Compute,
    Llm,
    Stt,
}

impl Capability {
    /// Only these need an AI profile.
    pub const fn needs_profile(self) -> bool {
        matches!(self, Self::Llm | Self::Stt)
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

pub const KINDS: [KindInfo; 7] = [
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
        name: "stt.words",
        capability: Capability::Stt,
        default_priority: Priority::Now,
    },
];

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
