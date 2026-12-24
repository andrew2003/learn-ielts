//! Who is calling: the public keys, the list of revoked sessions, and the check of a token.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use common::auth::{AccessClaims, AccessTokenVerifier, Jwks, StepUpClaims, VerifyError};
use common::events::Clock;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::domain::revoked::RevokedSessions;
use crate::upstream::IdentityClient;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    /// No token, a bad token or an expired one: the app signs in or refreshes.
    Unauthenticated,
    SessionRevoked,
    /// No public key is loaded yet, so nobody can be told apart.
    Unavailable,
}

pub fn unix_ms(clock: &dyn Clock) -> u64 {
    u64::try_from(clock.now().unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
}

pub struct Auth {
    identity: IdentityClient,
    clock: Arc<dyn Clock>,
    keys: RwLock<Option<Arc<AccessTokenVerifier>>>,
    revoked: Mutex<RevokedSessions>,
    list_loaded: watch::Sender<bool>,
    /// Serialises key fetches that a token with an unknown `kid` asks for.
    unknown_kid_gate: AsyncMutex<()>,
    last_unknown_kid_fetch_ms: AtomicU64,
    unknown_kid_gap: Duration,
    lookback_minutes: u32,
    /// After this moment the learner routes are served even without the revoked list.
    open_at: Instant,
}

const NEVER: u64 = 0;

impl Auth {
    pub fn new(
        identity: IdentityClient,
        clock: Arc<dyn Clock>,
        unknown_kid_gap: Duration,
        lookback_minutes: u32,
        startup_budget: Duration,
    ) -> Self {
        Self {
            identity,
            clock,
            keys: RwLock::new(None),
            revoked: Mutex::new(RevokedSessions::new()),
            list_loaded: watch::channel(false).0,
            unknown_kid_gate: AsyncMutex::new(()),
            last_unknown_kid_fetch_ms: AtomicU64::new(NEVER),
            unknown_kid_gap,
            lookback_minutes,
            open_at: Instant::now() + startup_budget,
        }
    }

    pub fn has_keys(&self) -> bool {
        self.verifier().is_some()
    }

    pub fn revocation_list_loaded(&self) -> bool {
        *self.list_loaded.borrow()
    }

    fn verifier(&self) -> Option<Arc<AccessTokenVerifier>> {
        self.keys
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn lock_revoked(&self) -> std::sync::MutexGuard<'_, RevokedSessions> {
        self.revoked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits until the revoked list is loaded or the start-up budget is used up, whichever is
    /// first. A learner who is already studying is not blocked longer than that.
    pub async fn wait_until_open(&self) {
        let mut loaded = self.list_loaded.subscribe();
        let _ = tokio::time::timeout_at(self.open_at, loaded.wait_for(|loaded| *loaded)).await;
    }

    /// Resolves when the revoked list has been read; for tests and the start-up log.
    pub async fn wait_for_list(&self, limit: Duration) -> bool {
        let mut loaded = self.list_loaded.subscribe();
        matches!(
            tokio::time::timeout(limit, loaded.wait_for(|loaded| *loaded)).await,
            Ok(Ok(_))
        )
    }

    pub fn revoke(&self, session: Uuid, revoked_at_ms: u64) {
        let now = unix_ms(self.clock.as_ref());
        self.lock_revoked().insert(session, revoked_at_ms.min(now));
    }

    pub fn drop_expired(&self) {
        let now = unix_ms(self.clock.as_ref());
        self.lock_revoked().drop_expired(now);
    }

    pub fn is_revoked(&self, session: Uuid) -> bool {
        let now = unix_ms(self.clock.as_ref());
        self.lock_revoked().is_revoked(session, now)
    }

    /// Reads the public keys. A failure keeps the keys that are already loaded.
    pub async fn load_keys(&self) -> bool {
        match self.identity.jwks().await {
            Ok(jwks) => self.store_keys(&jwks),
            Err(error) => {
                tracing::warn!(error = %error, "cannot read the public keys from identity");
                false
            }
        }
    }

    fn store_keys(&self, jwks: &Jwks) -> bool {
        let verifier = AccessTokenVerifier::from_jwks(jwks);
        *self
            .keys
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(verifier));
        true
    }

    /// Reads the sessions revoked in the last minutes. After this the admin routes open.
    pub async fn load_revoked(&self) -> bool {
        match self.identity.revoked_since(self.lookback_minutes).await {
            Ok(items) => {
                {
                    let mut set = self.lock_revoked();
                    for item in items {
                        set.insert(item.session_id, item.revoked_at_ms);
                    }
                }
                self.list_loaded.send_replace(true);
                true
            }
            Err(error) => {
                tracing::warn!(error = %error, "cannot read the revoked sessions from identity");
                false
            }
        }
    }

    /// Checks a token: signature, algorithm, issuer, expiry, then the revoked list.
    pub async fn verify(&self, token: &str) -> Result<AccessClaims, AuthFailure> {
        let verifier = self.verifier().ok_or(AuthFailure::Unavailable)?;
        let mut result = verifier.verify(token, self.clock.now());
        if result == Err(VerifyError::UnknownKey) {
            self.fetch_for_unknown_kid().await;
            if let Some(fresh) = self
                .verifier()
                .filter(|fresh| !Arc::ptr_eq(fresh, &verifier))
            {
                result = fresh.verify(token, self.clock.now());
            }
        }
        let claims = result.map_err(|_| AuthFailure::Unauthenticated)?;
        if self.is_revoked(claims.sid) {
            return Err(AuthFailure::SessionRevoked);
        }
        Ok(claims)
    }

    /// True when `token` proves that the person behind `claims` confirmed a dangerous action
    /// from this same session a few minutes ago.
    pub fn confirms(&self, token: &str, claims: &AccessClaims) -> bool {
        self.verifier()
            .and_then(|verifier| verifier.verify_step_up(token, self.clock.now()).ok())
            .is_some_and(|step_up: StepUpClaims| {
                step_up.sub == claims.sub && step_up.sid == claims.sid
            })
    }

    /// A token with a `kid` we do not know may mean that identity rotated its key. We look
    /// once, and not again for a while, so garbage cannot make the gateway hammer identity.
    async fn fetch_for_unknown_kid(&self) {
        let _gate = self.unknown_kid_gate.lock().await;
        let now = unix_ms(self.clock.as_ref());
        let last = self.last_unknown_kid_fetch_ms.load(Ordering::Acquire);
        let gap = u64::try_from(self.unknown_kid_gap.as_millis()).unwrap_or(u64::MAX);
        if last != NEVER && now < last.saturating_add(gap) {
            return;
        }
        self.last_unknown_kid_fetch_ms
            .store(now.max(1), Ordering::Release);
        self.load_keys().await;
    }
}
