//! A scripted `identity` for tests: it answers the way the test says and counts the calls.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use super::{Bands, Identity, IdentityError, Profile};

#[derive(Default)]
pub struct FakeIdentity {
    profile: Mutex<Option<Profile>>,
    down: Mutex<bool>,
    calls: AtomicUsize,
}

impl FakeIdentity {
    pub fn new() -> Self {
        Self::default()
    }

    /// What every following call answers (one profile for every user).
    pub fn answer(&self, profile: Profile) {
        *self
            .profile
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(profile);
    }

    /// Calls answer "unavailable" while this is set.
    pub fn down(&self, down: bool) {
        *self
            .down
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = down;
    }

    /// How many calls were made.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// A profile for tests: this zone and these minutes, chosen by the learner, with no band.
    pub fn profile_of(version: i32, tz: &str, minutes_per_day: i16) -> Profile {
        Profile {
            version,
            tz: tz.to_owned(),
            locale: "vi".to_owned(),
            minutes_per_day,
            days_per_week: 5,
            weakest_skill: None,
            exam_date: None,
            reminder_time: None,
            current_band: Bands::default(),
            target_band: Bands::default(),
            chosen_minutes: true,
            chosen_days: true,
        }
    }
}

impl Identity for FakeIdentity {
    fn profile<'a>(&'a self, _user_id: Uuid) -> BoxFuture<'a, Result<Profile, IdentityError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let down = *self
            .down
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let profile = self
            .profile
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        Box::pin(async move {
            if down {
                return Err(IdentityError::Unavailable);
            }
            profile.ok_or(IdentityError::NotFound)
        })
    }
}
