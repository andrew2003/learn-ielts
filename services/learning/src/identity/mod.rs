//! The call this service makes to `identity`: the study profile of a learner. The code talks to
//! the [`Identity`] trait, so a test can script the answers.

use futures_util::future::BoxFuture;
use serde::Deserialize;
use time::{Date, Time};
use uuid::Uuid;

pub mod fake;
pub mod http;
pub mod profile;

/// The overall and the Listening band a learner declared, now or as the goal.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bands {
    pub overall: Option<f32>,
    pub listening: Option<f32>,
}

/// What this service reads of `UserProfile`. Every other field is dropped when the answer is
/// read, so no private value is ever kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub version: i32,
    pub tz: String,
    pub locale: String,
    pub minutes_per_day: i16,
    pub days_per_week: i16,
    pub weakest_skill: Option<String>,
    pub exam_date: Option<Date>,
    /// When the learner wants the daily reminder, on their clock.
    pub reminder_time: Option<Time>,
    pub current_band: Bands,
    pub target_band: Bands,
    /// Whether the learner chose the minutes; `false` when `identity` answered its default.
    pub chosen_minutes: bool,
    pub chosen_days: bool,
}

#[derive(Default, Deserialize)]
struct WireBands {
    #[serde(default)]
    overall: Option<f32>,
    #[serde(default)]
    listening: Option<f32>,
}

impl From<Option<WireBands>> for Bands {
    fn from(wire: Option<WireBands>) -> Self {
        let wire = wire.unwrap_or_default();
        Self {
            overall: wire.overall,
            listening: wire.listening,
        }
    }
}

#[derive(Deserialize)]
struct WireProfile {
    minutes_per_day: i16,
    days_per_week: i16,
    #[serde(default)]
    weakest_skill: Option<String>,
    #[serde(default)]
    exam_date: Option<String>,
    #[serde(default)]
    current_band: Option<WireBands>,
    #[serde(default)]
    target_band: Option<WireBands>,
    #[serde(default)]
    defaults_used: Vec<String>,
}

#[derive(Default, Deserialize)]
struct WireSettings {
    #[serde(default)]
    reminder_time: Option<String>,
}

#[derive(Deserialize)]
struct Wire {
    version: i32,
    tz: String,
    locale: String,
    profile: WireProfile,
    #[serde(default)]
    settings: Option<WireSettings>,
}

/// The date of `YYYY-MM-DD`.
pub(crate) fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Date::from_calendar_date(year, time::Month::try_from(month).ok()?, day).ok()
}

/// The time of `HH:MM`.
fn parse_time(text: &str) -> Option<Time> {
    let (hour, minute) = text.split_once(':')?;
    Time::from_hms(hour.parse().ok()?, minute.parse().ok()?, 0).ok()
}

impl Profile {
    /// Reads the body of `getUserProfile`; `None` when it is not one.
    pub fn from_body(bytes: &[u8]) -> Option<Self> {
        let wire: Wire = serde_json::from_slice(bytes).ok()?;
        let exam_date = match wire.profile.exam_date.as_deref() {
            None => None,
            Some(text) => Some(parse_date(text)?),
        };
        let chosen = |name: &str| !wire.profile.defaults_used.iter().any(|used| used == name);
        let chosen_minutes = chosen("minutes_per_day");
        let chosen_days = chosen("days_per_week");
        Some(Self {
            version: wire.version,
            tz: wire.tz,
            locale: wire.locale,
            minutes_per_day: wire.profile.minutes_per_day,
            days_per_week: wire.profile.days_per_week,
            weakest_skill: wire.profile.weakest_skill,
            exam_date,
            reminder_time: wire
                .settings
                .unwrap_or_default()
                .reminder_time
                .as_deref()
                .and_then(parse_time),
            current_band: wire.profile.current_band.into(),
            target_band: wire.profile.target_band.into(),
            chosen_minutes,
            chosen_days,
        })
    }
}

/// Why `identity` gave no profile. The text holds no value of the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    #[error("the user is not known")]
    NotFound,
    #[error("identity cannot answer now")]
    Unavailable,
}

pub trait Identity: Send + Sync {
    /// The profile of a user. The reply holds private values: it is never logged.
    fn profile<'a>(&'a self, user_id: Uuid) -> BoxFuture<'a, Result<Profile, IdentityError>>;
}

/// Used when `IDENTITY_URL` is not set: every call says identity is unavailable.
pub struct Unconfigured;

impl Identity for Unconfigured {
    fn profile<'a>(&'a self, _user_id: Uuid) -> BoxFuture<'a, Result<Profile, IdentityError>> {
        Box::pin(async { Err(IdentityError::Unavailable) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f10_r02_the_profile_body_is_read_and_private_fields_are_dropped() {
        let body = br#"{"user_id":"0192e1b4-2a6d-7c80-8f44-6b7a9c0d4001","version":3,
            "tz":"Asia/Tokyo","locale":"vi","settings":{"theme":"dark","reminder_time":"19:45"},
            "profile":{"current_band":{"overall":5.0,"listening":null},
            "target_band":{"listening":6.5},"exam_date":"2027-03-10",
            "weakest_skill":"writing","minutes_per_day":30,"days_per_week":4,
            "onboarding_done":true,"defaults_used":["days_per_week"]}}"#;
        let profile = Profile::from_body(body).unwrap();
        assert_eq!(profile.version, 3);
        assert_eq!(profile.reminder_time, Time::from_hms(19, 45, 0).ok());
        assert_eq!(profile.tz, "Asia/Tokyo");
        assert_eq!(profile.minutes_per_day, 30);
        assert_eq!(profile.weakest_skill.as_deref(), Some("writing"));
        assert_eq!(
            profile.exam_date,
            Date::from_calendar_date(2027, time::Month::March, 10).ok()
        );
        assert_eq!(profile.current_band.overall, Some(5.0));
        assert_eq!(profile.current_band.listening, None);
        assert_eq!(profile.target_band.listening, Some(6.5));
        assert!(profile.chosen_minutes);
        assert!(!profile.chosen_days);
        assert!(Profile::from_body(b"{}").is_none());
        assert!(Profile::from_body(b"nonsense").is_none());
    }
}
