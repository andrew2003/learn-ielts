//! Sessions that were signed out, kept until every token they could have signed is dead.

use std::collections::HashMap;

use uuid::Uuid;

/// An access token lives 600 seconds; the margin covers clock difference and a slow refresh.
pub const REVOKED_KEEP_MS: u64 = 660_000;

#[derive(Debug, Default)]
pub struct RevokedSessions {
    /// Session id to the time of revocation, in milliseconds since the epoch.
    revoked_at: HashMap<Uuid, u64>,
}

impl RevokedSessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// The same session may arrive twice (from the list and from an event); the earlier time wins.
    pub fn insert(&mut self, session: Uuid, revoked_at_ms: u64) {
        self.revoked_at
            .entry(session)
            .and_modify(|at| *at = (*at).min(revoked_at_ms))
            .or_insert(revoked_at_ms);
    }

    pub fn is_revoked(&self, session: Uuid, now_ms: u64) -> bool {
        self.revoked_at
            .get(&session)
            .is_some_and(|at| now_ms < at.saturating_add(REVOKED_KEEP_MS))
    }

    pub fn drop_expired(&mut self, now_ms: u64) {
        self.revoked_at
            .retain(|_, at| now_ms < at.saturating_add(REVOKED_KEEP_MS));
    }

    pub fn len(&self) -> usize {
        self.revoked_at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.revoked_at.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_stays_revoked_until_its_tokens_are_dead() {
        let mut set = RevokedSessions::new();
        let session = Uuid::from_u128(1);
        set.insert(session, 1_000);
        assert!(set.is_revoked(session, 1_000));
        assert!(set.is_revoked(session, 1_000 + REVOKED_KEEP_MS - 1));
        assert!(!set.is_revoked(session, 1_000 + REVOKED_KEEP_MS));
        assert!(!set.is_revoked(Uuid::from_u128(2), 1_000));
        set.drop_expired(1_000 + REVOKED_KEEP_MS);
        assert!(set.is_empty());
    }

    #[test]
    fn inserting_twice_keeps_one_entry_with_the_earlier_time() {
        let mut set = RevokedSessions::new();
        let session = Uuid::from_u128(1);
        set.insert(session, 5_000);
        set.insert(session, 1_000);
        set.insert(session, 9_000);
        assert_eq!(set.len(), 1);
        assert!(!set.is_revoked(session, 1_000 + REVOKED_KEEP_MS));
    }
}
