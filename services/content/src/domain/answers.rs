//! Which answer counts when a question has several (F01-R08). The one place that decides.

use serde::{Deserialize, Serialize};

/// Where an answer came from. The order of the variants is the order they are stored in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Original,
    Ai,
    User,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Ai => "ai",
            Self::User => "user",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "original" => Some(Self::Original),
            "ai" => Some(Self::Ai),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

/// The user's own edit wins over the book's answer, which wins over the AI's.
pub fn effective<'a>(
    user: Option<&'a [String]>,
    original: Option<&'a [String]>,
    ai: Option<&'a [String]>,
) -> Option<(Source, &'a [String])> {
    user.map(|accepted| (Source::User, accepted))
        .or_else(|| original.map(|accepted| (Source::Original, accepted)))
        .or_else(|| ai.map(|accepted| (Source::Ai, accepted)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r08_effective_answer_prefers_user_then_original_then_ai() {
        let user = vec!["u".to_owned()];
        let original = vec!["o".to_owned()];
        let ai = vec!["a".to_owned()];
        for mask in 0..8u8 {
            let u = (mask & 1 != 0).then_some(user.as_slice());
            let o = (mask & 2 != 0).then_some(original.as_slice());
            let a = (mask & 4 != 0).then_some(ai.as_slice());
            let expected = if u.is_some() {
                Some((Source::User, user.as_slice()))
            } else if o.is_some() {
                Some((Source::Original, original.as_slice()))
            } else if a.is_some() {
                Some((Source::Ai, ai.as_slice()))
            } else {
                None
            };
            assert_eq!(effective(u, o, a), expected, "mask {mask}");
        }
    }

    #[test]
    fn source_text_round_trips() {
        for source in [Source::Original, Source::Ai, Source::User] {
            assert_eq!(Source::parse(source.as_str()), Some(source));
        }
        assert_eq!(Source::parse("other"), None);
    }
}
