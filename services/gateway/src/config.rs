//! Settings of the gateway: environment names, defaults, and every limit as a named constant.

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::HeaderName;
use common::auth::{InternalKey, InternalKeyError};

use crate::domain::rate::Limits;
use crate::domain::routes::Upstream;
use crate::domain::version::Version;

pub const INTERNAL_AUTH_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const ALLOWED_ORIGINS_VAR: &str = "ALLOWED_ORIGINS";
pub const CLIENT_IP_HEADER_VAR: &str = "CLIENT_IP_HEADER";
pub const MIN_APP_VERSION_VAR: &str = "MIN_APP_VERSION";
pub const MAINTENANCE_VAR: &str = "MAINTENANCE_ENABLED";
pub const NATS_URL_VAR: &str = "NATS_URL";

/// Request body limit: files go straight to the file store, never through the gateway.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
pub const UPSTREAM_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a start waits for identity before the learner routes open without the list.
pub const STARTUP_BUDGET: Duration = Duration::from_secs(10);
/// Pause between two tries to read what identity owes the gateway.
pub const SYNC_RETRY_INTERVAL: Duration = Duration::from_secs(5);
pub const KEY_REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// An unknown `kid` may cause a key fetch at most this often.
pub const UNKNOWN_KID_FETCH_GAP: Duration = Duration::from_secs(30);
pub const IDENTITY_CALL_TIMEOUT: Duration = Duration::from_secs(5);
pub const REVOKED_LOOKBACK_MINUTES: u32 = 15;
pub const RETRY_AFTER_AUTH_SECS: u64 = 5;
pub const RETRY_AFTER_UPSTREAM_SECS: u64 = 2;
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(20);
pub const STREAM_QUEUE: usize = 256;
pub const MAX_STREAMS_PER_USER: usize = 5;

pub const DEFAULT_URLS: [(Upstream, &str); 5] = [
    (Upstream::Identity, "http://127.0.0.1:8081"),
    (Upstream::Content, "http://127.0.0.1:8082"),
    (Upstream::Practice, "http://127.0.0.1:8083"),
    (Upstream::Learning, "http://127.0.0.1:8084"),
    (Upstream::AiMedia, "http://127.0.0.1:8085"),
];

pub const fn url_var(upstream: Upstream) -> &'static str {
    match upstream {
        Upstream::Identity => "IDENTITY_URL",
        Upstream::Content => "CONTENT_URL",
        Upstream::Practice => "PRACTICE_URL",
        Upstream::Learning => "LEARNING_URL",
        Upstream::AiMedia => "AI_MEDIA_URL",
    }
}

/// Which `Origin` values may write with cookies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origins {
    /// A comma list from `ALLOWED_ORIGINS`, compared exactly.
    List(Vec<String>),
    /// Unset on a loopback bind: any `http://127.0.0.1:<port>` or `http://localhost:<port>`.
    Loopback,
}

impl Origins {
    pub fn allows(&self, origin: &str) -> bool {
        match self {
            Self::List(list) => list.iter().any(|allowed| allowed == origin),
            Self::Loopback => ["http://127.0.0.1:", "http://localhost:"]
                .iter()
                .any(|prefix| {
                    origin.strip_prefix(prefix).is_some_and(|port| {
                        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
                    })
                }),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SseSettings {
    pub heartbeat: Duration,
    pub queue: usize,
    pub streams_per_user: usize,
    pub replay_window_ms: u64,
    pub events_per_user: usize,
    pub events_total: usize,
}

impl Default for SseSettings {
    fn default() -> Self {
        Self {
            heartbeat: HEARTBEAT_INTERVAL,
            queue: STREAM_QUEUE,
            streams_per_user: MAX_STREAMS_PER_USER,
            replay_window_ms: crate::domain::sse::REPLAY_WINDOW_MS,
            events_per_user: crate::domain::sse::MAX_EVENTS_PER_USER,
            events_total: crate::domain::sse::MAX_EVENTS_TOTAL,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    pub total: Duration,
    pub startup_budget: Duration,
    pub retry_interval: Duration,
    pub key_refresh: Duration,
    pub unknown_kid_gap: Duration,
    pub identity_call: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: UPSTREAM_CONNECT_TIMEOUT,
            total: UPSTREAM_TOTAL_TIMEOUT,
            startup_budget: STARTUP_BUDGET,
            retry_interval: SYNC_RETRY_INTERVAL,
            key_refresh: KEY_REFRESH_INTERVAL,
            unknown_kid_gap: UNKNOWN_KID_FETCH_GAP,
            identity_call: IDENTITY_CALL_TIMEOUT,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Base URL per service (`http://host:port`, no path); `None` answers 503.
    pub urls: [(Upstream, Option<String>); 5],
    pub nats_url: Option<String>,
    pub internal_key: InternalKey,
    pub origins: Origins,
    pub client_ip_header: Option<HeaderName>,
    pub min_app_version: Version,
    pub maintenance_enabled: bool,
    pub limits: Limits,
    pub timeouts: Timeouts,
    pub sse: SseSettings,
    /// Put before every event subject (tests share one broker; a service never sets it).
    pub subject_prefix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not valid")]
    Invalid(&'static str),
    #[error("{0} must be set when the gateway listens on a non-loopback address")]
    Required(&'static str),
}

impl Config {
    /// Defaults for a gateway with no service behind it.
    pub fn new(internal_key: InternalKey, origins: Origins) -> Self {
        Self {
            urls: Upstream::ALL.map(|upstream| (upstream, None)),
            nats_url: None,
            internal_key,
            origins,
            client_ip_header: None,
            min_app_version: Version::ZERO,
            maintenance_enabled: false,
            limits: Limits::default(),
            timeouts: Timeouts::default(),
            sse: SseSettings::default(),
            subject_prefix: None,
        }
    }

    pub fn url_of(&self, upstream: Upstream) -> Option<&str> {
        self.urls
            .iter()
            .find(|(candidate, _)| *candidate == upstream)
            .and_then(|(_, url)| url.as_deref())
    }

    pub fn set_url(&mut self, upstream: Upstream, url: Option<String>) {
        for (candidate, slot) in &mut self.urls {
            if *candidate == upstream {
                *slot = url;
                return;
            }
        }
    }

    /// Reads the settings through `lookup` (the process environment in `main`). A wrong value
    /// stops the start; the error names the variable and never prints its value.
    pub fn from_lookup(
        bind: SocketAddr,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        let loopback = bind.ip().is_loopback();
        let present = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let internal_key = match present(INTERNAL_AUTH_KEY_VAR) {
            Some(text) => InternalKey::from_base64(&text).map_err(|error| match error {
                InternalKeyError::NotBase64 | InternalKeyError::TooShort => {
                    ConfigError::Invalid(INTERNAL_AUTH_KEY_VAR)
                }
            })?,
            None if loopback => {
                tracing::warn!("INTERNAL_AUTH_KEY is not set: the fixed development key is used");
                InternalKey::development()
            }
            None => return Err(ConfigError::Required(INTERNAL_AUTH_KEY_VAR)),
        };
        let origins = match present(ALLOWED_ORIGINS_VAR) {
            Some(text) => {
                let list: Vec<String> = text
                    .split(',')
                    .map(|part| part.trim().to_owned())
                    .filter(|part| !part.is_empty())
                    .collect();
                if list.is_empty() {
                    return Err(ConfigError::Invalid(ALLOWED_ORIGINS_VAR));
                }
                Origins::List(list)
            }
            None if loopback => Origins::Loopback,
            None => return Err(ConfigError::Required(ALLOWED_ORIGINS_VAR)),
        };
        let mut config = Self::new(internal_key, origins);
        for (upstream, default) in DEFAULT_URLS {
            let name = url_var(upstream);
            let url = present(name).unwrap_or_else(|| default.to_owned());
            config.set_url(
                upstream,
                Some(clean_base_url(&url).ok_or(ConfigError::Invalid(name))?),
            );
        }
        config.nats_url = present(NATS_URL_VAR);
        if let Some(name) = present(CLIENT_IP_HEADER_VAR) {
            config.client_ip_header = Some(
                HeaderName::from_bytes(name.trim().as_bytes())
                    .map_err(|_| ConfigError::Invalid(CLIENT_IP_HEADER_VAR))?,
            );
        }
        if let Some(text) = present(MIN_APP_VERSION_VAR) {
            config.min_app_version =
                Version::parse(&text).map_err(|_| ConfigError::Invalid(MIN_APP_VERSION_VAR))?;
        }
        if let Some(text) = present(MAINTENANCE_VAR) {
            config.maintenance_enabled = match text.trim() {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => return Err(ConfigError::Invalid(MAINTENANCE_VAR)),
            };
        }
        Ok(config)
    }
}

/// `http://host:port` only: no credentials, no path, no query. The gateway adds the request
/// path itself.
fn clean_base_url(text: &str) -> Option<String> {
    let trimmed = text.trim().trim_end_matches('/');
    let rest = trimmed.strip_prefix("http://")?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return None;
    }
    Some(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    fn loopback() -> SocketAddr {
        "127.0.0.1:8080".parse().unwrap()
    }

    fn public() -> SocketAddr {
        "0.0.0.0:8080".parse().unwrap()
    }

    #[test]
    fn loopback_needs_nothing_and_uses_the_documented_urls() {
        let config = Config::from_lookup(loopback(), lookup(&[])).unwrap();
        assert_eq!(
            config.url_of(Upstream::Identity),
            Some("http://127.0.0.1:8081")
        );
        assert_eq!(
            config.url_of(Upstream::AiMedia),
            Some("http://127.0.0.1:8085")
        );
        assert_eq!(config.origins, Origins::Loopback);
        assert_eq!(config.min_app_version, Version::ZERO);
        assert!(config.nats_url.is_none());
    }

    #[test]
    fn another_bind_refuses_to_start_without_origins_or_key() {
        let key = base64_key();
        let error =
            Config::from_lookup(public(), lookup(&[(INTERNAL_AUTH_KEY_VAR, &key)])).unwrap_err();
        assert_eq!(error, ConfigError::Required(ALLOWED_ORIGINS_VAR));
        let error = Config::from_lookup(
            public(),
            lookup(&[(ALLOWED_ORIGINS_VAR, "https://a.example")]),
        )
        .unwrap_err();
        assert_eq!(error, ConfigError::Required(INTERNAL_AUTH_KEY_VAR));
        let ok = Config::from_lookup(
            public(),
            lookup(&[
                (INTERNAL_AUTH_KEY_VAR, &key),
                (ALLOWED_ORIGINS_VAR, "https://a.example, https://b.example"),
            ]),
        )
        .unwrap();
        assert!(ok.origins.allows("https://b.example"));
        assert!(!ok.origins.allows("https://c.example"));
    }

    fn base64_key() -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode([7u8; 32])
    }

    #[test]
    fn a_wrong_value_names_the_variable_and_not_the_value() {
        let secret = "super-secret-value";
        for (name, value) in [
            (INTERNAL_AUTH_KEY_VAR, secret),
            (MIN_APP_VERSION_VAR, secret),
            (CLIENT_IP_HEADER_VAR, "bad header name"),
            ("IDENTITY_URL", "https://tls.example"),
            ("CONTENT_URL", "http://user:pass@host:1"),
            (MAINTENANCE_VAR, secret),
        ] {
            let error = Config::from_lookup(loopback(), lookup(&[(name, value)])).unwrap_err();
            let text = error.to_string();
            assert!(text.contains(name), "{text}");
            assert!(!text.contains(secret) && !text.contains("pass"), "{text}");
        }
    }

    #[test]
    fn loopback_origins_match_a_port_only() {
        let origins = Origins::Loopback;
        assert!(origins.allows("http://127.0.0.1:5173"));
        assert!(origins.allows("http://localhost:5373"));
        for bad in [
            "http://127.0.0.1",
            "http://127.0.0.1:",
            "http://127.0.0.1:80/x",
            "https://127.0.0.1:5173",
            "http://evil.example",
            "http://127.0.0.1.evil.example:80",
            "http://localhost:80@evil.example",
        ] {
            assert!(!origins.allows(bad), "{bad}");
        }
    }

    #[test]
    fn optional_settings_are_read() {
        let config = Config::from_lookup(
            loopback(),
            lookup(&[
                (MIN_APP_VERSION_VAR, "0.2.0"),
                (CLIENT_IP_HEADER_VAR, "CF-Connecting-IP"),
                (NATS_URL_VAR, "nats://127.0.0.1:4222"),
                (MAINTENANCE_VAR, "true"),
                ("PRACTICE_URL", "http://10.0.0.5:9000/"),
            ]),
        )
        .unwrap();
        assert_eq!(config.min_app_version.to_string(), "0.2.0");
        assert_eq!(
            config.client_ip_header.as_ref().unwrap().as_str(),
            "cf-connecting-ip"
        );
        assert_eq!(config.nats_url.as_deref(), Some("nats://127.0.0.1:4222"));
        assert!(config.maintenance_enabled);
        assert_eq!(
            config.url_of(Upstream::Practice),
            Some("http://10.0.0.5:9000")
        );
    }
}
