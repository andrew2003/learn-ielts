//! Putting the gateway together: the shared state, the background work, and the router.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use common::events::{Clock, SystemClock};
use tokio::task::JoinHandle;

use crate::api;
use crate::auth::{Auth, unix_ms};
use crate::config::{Config, REVOKED_LOOKBACK_MINUTES};
use crate::domain::rate::{Bucket, Decision, RateLimiter};
use crate::domain::routes::Upstream;
use crate::events::{Hub, Listener, spawn_listener};
use crate::upstream::{IdentityClient, UpstreamClient};

/// What a test (or `main`) can replace: today only the clock.
pub struct Deps {
    pub clock: Arc<dyn Clock>,
}

impl Deps {
    pub fn system() -> Self {
        Self {
            clock: Arc::new(SystemClock),
        }
    }
}

pub struct AppState {
    pub config: Config,
    pub clock: Arc<dyn Clock>,
    pub auth: Arc<Auth>,
    pub hub: Arc<Hub>,
    pub upstream: UpstreamClient,
    limiter: Mutex<RateLimiter>,
    listener: Option<Listener>,
}

impl AppState {
    /// Checks and counts one request against a budget, in one step under one lock.
    pub fn limit(&self, bucket: Bucket, key: &str, now_ms: u64) -> Decision {
        self.limiter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .check(bucket, key, now_ms)
    }

    pub fn nats_connected(&self) -> bool {
        self.listener.as_ref().is_some_and(Listener::is_connected)
    }
}

pub struct App {
    router: Router,
    state: Arc<AppState>,
    tasks: Vec<JoinHandle<()>>,
}

impl App {
    pub fn state(&self) -> &Arc<AppState> {
        &self.state
    }

    /// A copy of the router; the tasks keep running while this `App` lives.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// Hands the router over and lets the background work run for the life of the process.
    pub fn into_router(self) -> Router {
        let router = self.router.clone();
        std::mem::forget(self);
        router
    }

    /// Waits until identity's revoked list has been read. `false` when the limit passes first.
    pub async fn wait_for_revocation_list(&self, limit: Duration) -> bool {
        self.state.auth.wait_for_list(limit).await
    }
}

impl Drop for App {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Builds the gateway and starts its background work. It returns at once: requests that need
/// the revoked list wait for it (up to the start-up budget), the admin routes stay closed.
pub async fn build_app(config: Config, deps: Deps) -> App {
    let clock = deps.clock;
    let upstream = UpstreamClient::new(config.timeouts.connect, config.timeouts.total);
    let identity = IdentityClient::new(
        config.url_of(Upstream::Identity).map(str::to_owned),
        upstream.clone(),
        config.internal_key.clone(),
        clock.clone(),
        config.timeouts.identity_call,
    );
    let auth = Arc::new(Auth::new(
        identity,
        clock.clone(),
        config.timeouts.unknown_kid_gap,
        REVOKED_LOOKBACK_MINUTES,
        config.timeouts.startup_budget,
    ));
    let hub = Hub::new(config.sse, clock.clone());
    // Listen first, read the list second: a session revoked in between is then seen twice
    // (harmless) instead of never.
    let listener = match &config.nats_url {
        Some(url) => {
            spawn_listener(
                url,
                config.subject_prefix.as_deref(),
                hub.clone(),
                auth.clone(),
                clock.clone(),
            )
            .await
        }
        None => None,
    };
    let state = Arc::new(AppState {
        limiter: Mutex::new(RateLimiter::new(config.limits)),
        config,
        clock,
        auth,
        hub,
        upstream,
        listener,
    });
    let task = tokio::spawn(keep_in_sync(state.clone()));
    App {
        router: api::router(state.clone()),
        state,
        tasks: vec![task],
    }
}

/// Reads what identity owes the gateway until it has it, then keeps the keys fresh and the
/// revoked list short.
async fn keep_in_sync(state: Arc<AppState>) {
    let timeouts = state.config.timeouts;
    let mut last_keys_ms: Option<u64> = None;
    let refresh_ms = u64::try_from(timeouts.key_refresh.as_millis()).unwrap_or(u64::MAX);
    loop {
        let now = unix_ms(state.clock.as_ref());
        let keys_due = match last_keys_ms {
            None => true,
            Some(at) => !state.auth.has_keys() || now >= at.saturating_add(refresh_ms),
        };
        if keys_due {
            if state.auth.load_keys().await {
                last_keys_ms = Some(now);
            } else if !state.auth.has_keys() {
                last_keys_ms = None;
            }
        }
        if !state.auth.revocation_list_loaded() && !state.auth.load_revoked().await {
            tracing::warn!("revoked sessions are not known yet; admin routes stay closed");
        }
        state.auth.drop_expired();
        tokio::time::sleep(timeouts.retry_interval).await;
    }
}
