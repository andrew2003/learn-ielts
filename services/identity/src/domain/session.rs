//! Lifetimes and the refresh-token rules. Pure: the store supplies the facts, this decides.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};

use super::random::RandomSource;

/// A session ends 30 days after its last refresh...
pub const SESSION_IDLE_DAYS: i64 = 30;
/// ...and never later than 90 days after it began.
pub const SESSION_MAX_DAYS: i64 = 90;
/// A refresh value that was just replaced still works this long (two tabs of one browser).
pub const REFRESH_GRACE_SECS: i64 = 10;
/// Replaced refresh values stay on record this long, so that a reuse is told from an unknown value.
pub const ROTATED_TOKEN_KEEP_DAYS: i64 = 7;
pub const REFRESH_COOKIE_MAX_AGE_SECS: i64 = SESSION_IDLE_DAYS * 24 * 3600;
const REFRESH_TOKEN_BYTES: usize = 32;

pub fn session_expiry(now: OffsetDateTime, created_at: OffsetDateTime) -> OffsetDateTime {
    let idle_end = now + Duration::days(SESSION_IDLE_DAYS);
    let absolute_end = created_at + Duration::days(SESSION_MAX_DAYS);
    idle_end.min(absolute_end)
}

/// 32 random bytes as base64url, or `None` when the source cannot deliver.
pub fn new_refresh_token(random: &dyn RandomSource) -> Option<String> {
    let mut bytes = [0u8; REFRESH_TOKEN_BYTES];
    random
        .fill(&mut bytes)
        .then(|| URL_SAFE_NO_PAD.encode(bytes))
}

/// Only this hash is stored.
pub fn hash_refresh_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// What the store knows about a session when a refresh value arrives.
#[derive(Debug, Clone)]
pub struct SessionFacts<'a> {
    pub revoked: bool,
    pub expires_at: OffsetDateTime,
    pub current_hash: &'a [u8],
    pub previous_hash: Option<&'a [u8]>,
    pub rotated_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshDecision {
    /// The current value: issue a new one.
    Rotate,
    /// The value that was replaced a moment ago: answer, but do not issue another refresh value.
    Grace,
    /// A replaced value after the grace time, or any older one: the session is stolen.
    Reused,
    Revoked,
    Expired,
}

pub fn decide_refresh(
    facts: &SessionFacts<'_>,
    presented_hash: &[u8],
    now: OffsetDateTime,
) -> RefreshDecision {
    if facts.revoked {
        return RefreshDecision::Revoked;
    }
    if facts.expires_at <= now {
        return RefreshDecision::Expired;
    }
    if facts.current_hash == presented_hash {
        return RefreshDecision::Rotate;
    }
    let within_grace = facts
        .rotated_at
        .is_some_and(|rotated| now - rotated <= Duration::seconds(REFRESH_GRACE_SECS));
    if facts.previous_hash == Some(presented_hash) && within_grace {
        return RefreshDecision::Grace;
    }
    RefreshDecision::Reused
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + seconds).unwrap()
    }

    #[test]
    fn expiry_is_thirty_days_from_now_but_never_past_ninety_from_creation() {
        let created = at(0);
        let day = 24 * 3600;
        assert_eq!(session_expiry(created, created), at(30 * day));
        assert_eq!(session_expiry(at(40 * day), created), at(70 * day));
        assert_eq!(session_expiry(at(70 * day), created), at(90 * day));
        assert_eq!(session_expiry(at(89 * day), created), at(90 * day));
    }

    fn facts<'a>(
        current: &'a [u8],
        previous: Option<&'a [u8]>,
        rotated: Option<i64>,
    ) -> SessionFacts<'a> {
        SessionFacts {
            revoked: false,
            expires_at: at(1_000_000),
            current_hash: current,
            previous_hash: previous,
            rotated_at: rotated.map(at),
        }
    }

    #[test]
    fn refresh_decisions() {
        let current = b"new".as_slice();
        let previous = b"old".as_slice();
        let facts = facts(current, Some(previous), Some(100));
        assert_eq!(
            decide_refresh(&facts, current, at(500)),
            RefreshDecision::Rotate
        );
        assert_eq!(
            decide_refresh(&facts, previous, at(100)),
            RefreshDecision::Grace
        );
        assert_eq!(
            decide_refresh(&facts, previous, at(110)),
            RefreshDecision::Grace
        );
        assert_eq!(
            decide_refresh(&facts, previous, at(111)),
            RefreshDecision::Reused
        );
        assert_eq!(
            decide_refresh(&facts, b"older", at(101)),
            RefreshDecision::Reused
        );
    }

    #[test]
    fn revoked_and_expired_win_over_the_token_check() {
        let current = b"new".as_slice();
        let mut revoked = facts(current, None, None);
        revoked.revoked = true;
        assert_eq!(
            decide_refresh(&revoked, current, at(1)),
            RefreshDecision::Revoked
        );
        let live = facts(current, None, None);
        assert_eq!(
            decide_refresh(&live, current, at(1_000_000)),
            RefreshDecision::Expired
        );
        assert_eq!(
            decide_refresh(&live, b"x", at(1_000_001)),
            RefreshDecision::Expired
        );
    }

    #[test]
    fn the_stored_hash_is_not_the_token() {
        let token = "abc";
        let hash = hash_refresh_token(token);
        assert_eq!(hash.len(), 32);
        assert_ne!(hash, token.as_bytes());
        assert_eq!(hash, hash_refresh_token(token));
        assert_ne!(hash, hash_refresh_token("abd"));
    }
}
