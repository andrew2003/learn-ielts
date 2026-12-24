//! Entitlement groups: what a group may set, and how several groups combine.

use std::collections::BTreeMap;

use common::audit::Code;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_NAME_CHARS: usize = 60;
pub const MAX_GROUPS: usize = 100;
pub const MAX_GROUPS_PER_USER: usize = 20;
const MAX_FLAGS: usize = 50;

/// The limits a group can set; an absent one is not set by the group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_jobs_per_day: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaking_minutes_per_month: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_mb: Option<i64>,
}

pub type Flags = BTreeMap<String, bool>;

impl Limits {
    /// `None` when a key is unknown or a value is not a whole number of zero or more.
    pub fn parse(value: &Value) -> Option<Self> {
        let mut limits = Self::default();
        for (name, value) in value.as_object()? {
            let number = value.as_i64().filter(|number| *number >= 0)?;
            let slot = match name.as_str() {
                "ai_jobs_per_day" => &mut limits.ai_jobs_per_day,
                "speaking_minutes_per_month" => &mut limits.speaking_minutes_per_month,
                "storage_mb" => &mut limits.storage_mb,
                _ => return None,
            };
            *slot = Some(number);
        }
        Some(limits)
    }

    /// The more generous value of each limit.
    #[must_use]
    pub fn most_generous(self, other: Self) -> Self {
        Self {
            ai_jobs_per_day: self.ai_jobs_per_day.max(other.ai_jobs_per_day),
            speaking_minutes_per_month: self
                .speaking_minutes_per_month
                .max(other.speaking_minutes_per_month),
            storage_mb: self.storage_mb.max(other.storage_mb),
        }
    }
}

/// Flags are switches with identifier names, at most [`MAX_FLAGS`] of them.
pub fn parse_flags(value: &Value) -> Option<Flags> {
    let object = value.as_object()?;
    if object.len() > MAX_FLAGS {
        return None;
    }
    object
        .iter()
        .map(|(name, on)| {
            Code::new(name)?;
            Some((name.clone(), on.as_bool()?))
        })
        .collect()
}

/// A flag is on when any group turns it on.
pub fn combine_flags(flags: impl IntoIterator<Item = Flags>) -> Flags {
    let mut combined = Flags::new();
    for (name, on) in flags.into_iter().flatten() {
        *combined.entry(name).or_insert(false) |= on;
    }
    combined
}

/// The name without surrounding spaces, or `None` when it cannot name a group.
pub fn group_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    ((1..=MAX_NAME_CHARS).contains(&name.chars().count()) && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn f14_r08_several_groups_give_the_most_generous_values() {
        let small = Limits::parse(&json!({"ai_jobs_per_day": 5, "storage_mb": 100})).unwrap();
        let big = Limits::parse(&json!({"ai_jobs_per_day": 20})).unwrap();

        let both = small.most_generous(big);

        assert_eq!(
            serde_json::to_value(both).unwrap(),
            json!({"ai_jobs_per_day": 20, "storage_mb": 100})
        );
        let flags = combine_flags([
            parse_flags(&json!({"a": true, "b": false})).unwrap(),
            parse_flags(&json!({"a": false, "c": false})).unwrap(),
        ]);
        assert_eq!(
            serde_json::to_value(flags).unwrap(),
            json!({"a": true, "b": false, "c": false})
        );
    }

    #[test]
    fn f14_r08_group_input_is_checked() {
        for value in [
            json!(1),
            json!({"essays": 1}),
            json!({"storage_mb": -1}),
            json!({"storage_mb": 1.5}),
            json!({"storage_mb": null}),
        ] {
            assert_eq!(Limits::parse(&value), None, "{value}");
        }
        assert_eq!(parse_flags(&json!({"a b": true})), None);
        assert_eq!(parse_flags(&json!({"a": "yes"})), None);
        assert_eq!(group_name("  Class A "), Some("Class A".to_owned()));
        assert_eq!(group_name("   "), None);
        assert_eq!(group_name("a\nb"), None);
        assert_eq!(group_name(&"a".repeat(MAX_NAME_CHARS + 1)), None);
    }
}
