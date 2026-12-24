//! The profile of a learner as this service uses it: a copy of what `identity` answered, asked
//! again when it is older than [`FRESH_FOR`] or when an event said it changed. When `identity`
//! does not answer, the old copy is used; with no copy, the defaults. No value of a profile is
//! logged.

use time::{Date, Duration, OffsetDateTime, Time};
use uuid::Uuid;

use super::{Bands, IdentityError, Profile};
use crate::app::AppState;
use crate::store::{profiles, zone};

/// The zone used when the learner's is not known (Vietnam has no summer time).
pub const DEFAULT_TZ: &str = "Asia/Ho_Chi_Minh";
pub const DEFAULT_LOCALE: &str = "vi";
pub const DEFAULT_MINUTES: i32 = 20;
pub const DEFAULT_DAYS: i32 = 5;
/// A copy younger than this, and not marked stale, is used as it is.
pub const FRESH_FOR: Duration = Duration::minutes(5);

/// What the rest of the service reads of a profile.
#[derive(Debug, Clone, PartialEq)]
pub struct LearnerProfile {
    pub tz: String,
    /// `vi` or `en`: the language of what the service writes for the learner.
    pub locale: String,
    pub minutes_per_day: i32,
    pub days_per_week: i32,
    pub weakest_skill: Option<String>,
    pub exam_date: Option<Date>,
    pub reminder_time: Option<Time>,
    pub current_band: Bands,
    pub target_band: Bands,
    pub chosen_minutes: bool,
    pub chosen_days: bool,
}

impl LearnerProfile {
    pub fn defaults() -> Self {
        Self {
            tz: DEFAULT_TZ.to_owned(),
            locale: DEFAULT_LOCALE.to_owned(),
            minutes_per_day: DEFAULT_MINUTES,
            days_per_week: DEFAULT_DAYS,
            weakest_skill: None,
            exam_date: None,
            reminder_time: None,
            current_band: Bands::default(),
            target_band: Bands::default(),
            chosen_minutes: false,
            chosen_days: false,
        }
    }

    fn from_profile(profile: &Profile) -> Self {
        Self {
            tz: profile.tz.clone(),
            locale: profile.locale.clone(),
            minutes_per_day: i32::from(profile.minutes_per_day),
            days_per_week: i32::from(profile.days_per_week),
            weakest_skill: profile.weakest_skill.clone(),
            exam_date: profile.exam_date,
            reminder_time: profile.reminder_time,
            current_band: profile.current_band,
            target_band: profile.target_band,
            chosen_minutes: profile.chosen_minutes,
            chosen_days: profile.chosen_days,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    UseCopy,
    Ask,
}

/// Whether the stored copy can be used without asking.
pub fn decide(copy: Option<(bool, OffsetDateTime)>, now: OffsetDateTime) -> Step {
    match copy {
        Some((false, fetched_at)) if now - fetched_at < FRESH_FOR && fetched_at <= now => {
            Step::UseCopy
        }
        _ => Step::Ask,
    }
}

/// What to use after asking `identity`: its answer, else the old copy, else the defaults.
pub fn settle(
    asked: Result<Profile, IdentityError>,
    copy: Option<&Profile>,
) -> (LearnerProfile, bool) {
    match (asked, copy) {
        (Ok(profile), _) => (LearnerProfile::from_profile(&profile), true),
        (Err(_), Some(old)) => (LearnerProfile::from_profile(old), false),
        (Err(_), None) => (LearnerProfile::defaults(), false),
    }
}

/// The profile of the learner now. Never fails: a problem with `identity` or the database
/// gives the best value known, down to the defaults.
pub async fn for_user(state: &AppState, user_id: Uuid, now: OffsetDateTime) -> LearnerProfile {
    let copy = match state.pool.acquire().await {
        Ok(mut conn) => profiles::find(&mut conn, user_id)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(error = %error, "cannot read the profile copy");
                None
            }),
        Err(error) => {
            tracing::warn!(error = %error, "cannot read the profile copy");
            None
        }
    };
    let state_of_copy = copy.as_ref().map(|copy| (copy.stale, copy.fetched_at));
    let mut profile = match decide(state_of_copy, now) {
        Step::UseCopy => copy.as_ref().map_or_else(LearnerProfile::defaults, |copy| {
            LearnerProfile::from_profile(&copy.profile)
        }),
        Step::Ask => {
            let asked = state.identity.profile(user_id).await;
            if let Err(error) = &asked {
                tracing::warn!(error = %error, "identity gave no profile");
            }
            let (profile, fresh) = settle(asked.clone(), copy.as_ref().map(|copy| &copy.profile));
            if fresh && let Ok(answer) = &asked {
                keep(state, user_id, answer, now).await;
            }
            profile
        }
    };
    if !known_zone(state, &profile.tz).await {
        tracing::warn!("a time zone is not known: the default zone is used");
        DEFAULT_TZ.clone_into(&mut profile.tz);
    }
    profile
}

async fn keep(state: &AppState, user_id: Uuid, profile: &Profile, now: OffsetDateTime) {
    let saved = match state.pool.acquire().await {
        Ok(mut conn) => profiles::save(&mut conn, user_id, profile, now)
            .await
            .map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    if let Err(error) = saved {
        tracing::warn!(error = %error, "cannot keep the profile copy");
    }
}

async fn known_zone(state: &AppState, tz: &str) -> bool {
    if tz == DEFAULT_TZ {
        return true;
    }
    match state.pool.acquire().await {
        Ok(mut conn) => zone::is_zone(&mut conn, tz).await.unwrap_or(false),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(tz: &str) -> Profile {
        Profile {
            version: 1,
            tz: tz.to_owned(),
            locale: "vi".to_owned(),
            minutes_per_day: 40,
            days_per_week: 3,
            weakest_skill: Some("listening".to_owned()),
            exam_date: None,
            reminder_time: None,
            current_band: Bands::default(),
            target_band: Bands::default(),
            chosen_minutes: true,
            chosen_days: true,
        }
    }

    #[test]
    fn f10_r02_a_fresh_copy_is_used_and_an_old_or_stale_one_is_asked_again() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        assert_eq!(decide(None, now), Step::Ask);
        assert_eq!(
            decide(Some((false, now - Duration::minutes(4))), now),
            Step::UseCopy
        );
        assert_eq!(
            decide(Some((false, now - Duration::minutes(5))), now),
            Step::Ask
        );
        assert_eq!(
            decide(Some((true, now - Duration::seconds(1))), now),
            Step::Ask
        );
        assert_eq!(
            decide(Some((false, now + Duration::minutes(1))), now),
            Step::Ask
        );
    }

    #[test]
    fn f10_r02_when_identity_is_down_the_old_copy_then_the_defaults_are_used() {
        let old = profile("Asia/Tokyo");
        let (used, fresh) = settle(Err(IdentityError::Unavailable), Some(&old));
        assert_eq!(
            (used.tz.as_str(), used.minutes_per_day, fresh),
            ("Asia/Tokyo", 40, false)
        );
        let (used, fresh) = settle(Err(IdentityError::NotFound), None);
        assert_eq!(used, LearnerProfile::defaults());
        assert!(!fresh);
        let (used, fresh) = settle(Ok(profile("America/New_York")), Some(&old));
        assert_eq!((used.tz.as_str(), fresh), ("America/New_York", true));
    }
}
