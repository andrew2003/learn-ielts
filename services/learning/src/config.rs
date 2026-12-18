//! Settings from environment variables. Errors name the variable, never its value.

use std::net::SocketAddr;

use common::auth::InternalKey;

pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
pub const DATABASE_ADMIN_URL_VAR: &str = "DATABASE_ADMIN_URL";
pub const INTERNAL_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const NATS_URL_VAR: &str = "NATS_URL";
pub const PRACTICE_URL_VAR: &str = "PRACTICE_URL";
pub const CONTENT_URL_VAR: &str = "CONTENT_URL";
pub const AI_MEDIA_URL_VAR: &str = "AI_MEDIA_URL";
pub const IDENTITY_URL_VAR: &str = "IDENTITY_URL";
pub const TRANSLATE_WAIT_VAR: &str = "TRANSLATE_WAIT_SECONDS";
pub const APPLY_SWEEP_VAR: &str = "APPLY_SWEEP_MS";
pub const YOUGLISH_VAR: &str = "YOUGLISH_ALLOWED";
/// How often the grading events are turned into error rows, when `APPLY_SWEEP_MS` is not set.
pub const DEFAULT_APPLY_SWEEP_MS: u64 = 2_000;
const APPLY_SWEEP_RANGE: std::ops::RangeInclusive<u64> = 50..=60_000;
/// How long a translation call waits for its job, when `TRANSLATE_WAIT_SECONDS` is not set.
pub const DEFAULT_TRANSLATE_WAIT_SECONDS: u64 = 15;
const TRANSLATE_WAIT_RANGE: std::ops::RangeInclusive<u64> = 1..=60;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not valid")]
    Invalid(&'static str),
    #[error("{0} must be set when the service does not listen on loopback only")]
    RequiredOnOpenBind(&'static str),
}

pub struct Config {
    pub database_url: String,
    pub database_admin_url: Option<String>,
    pub internal_key: Option<InternalKey>,
    /// Where NATS is. Without it the service serves and listens to nothing.
    pub nats_url: Option<String>,
    /// Where `practice` is. Without it the exam lock never closes anything.
    pub practice_url: Option<String>,
    /// Where `content` is. Without it no transcript can be read.
    pub content_url: Option<String>,
    /// Where `ai-media` is. Without it a translation that is not stored cannot be made.
    pub ai_media_url: Option<String>,
    /// Where `identity` is. Without it every learner has the default zone and plan.
    pub identity_url: Option<String>,
    /// Seconds a translation call waits for its job before it answers `202`.
    pub translate_wait_seconds: u64,
    /// Milliseconds between two sweeps that turn grading events into error rows.
    pub apply_sweep_ms: u64,
    /// Whether the app may show the YouGlish player next to a word.
    pub youglish_allowed: bool,
}

fn present(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    pub fn from_lookup(get: &dyn Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database_url =
            present(get(DATABASE_URL_VAR)).ok_or(ConfigError::Missing(DATABASE_URL_VAR))?;
        let internal_key = match present(get(INTERNAL_KEY_VAR)) {
            None => None,
            Some(text) => Some(
                InternalKey::from_base64(&text)
                    .map_err(|_| ConfigError::Invalid(INTERNAL_KEY_VAR))?,
            ),
        };
        Ok(Self {
            database_url,
            database_admin_url: present(get(DATABASE_ADMIN_URL_VAR)),
            internal_key,
            nats_url: present(get(NATS_URL_VAR)),
            practice_url: service_url(get, PRACTICE_URL_VAR)?,
            content_url: service_url(get, CONTENT_URL_VAR)?,
            ai_media_url: service_url(get, AI_MEDIA_URL_VAR)?,
            identity_url: service_url(get, IDENTITY_URL_VAR)?,
            youglish_allowed: match present(get(YOUGLISH_VAR)).as_deref().map(str::trim) {
                None | Some("true") => true,
                Some("false") => false,
                Some(_) => return Err(ConfigError::Invalid(YOUGLISH_VAR)),
            },
            apply_sweep_ms: match present(get(APPLY_SWEEP_VAR)) {
                None => DEFAULT_APPLY_SWEEP_MS,
                Some(text) => text
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|millis| APPLY_SWEEP_RANGE.contains(millis))
                    .ok_or(ConfigError::Invalid(APPLY_SWEEP_VAR))?,
            },
            translate_wait_seconds: match present(get(TRANSLATE_WAIT_VAR)) {
                None => DEFAULT_TRANSLATE_WAIT_SECONDS,
                Some(text) => text
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|seconds| TRANSLATE_WAIT_RANGE.contains(seconds))
                    .ok_or(ConfigError::Invalid(TRANSLATE_WAIT_VAR))?,
            },
        })
    }
}

/// The host of `http(s)://host[:port]/...`, without brackets.
fn host_of(url: &str) -> Option<&str> {
    let authority = url.split_once("://")?.1.split('/').next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    if let Some(inner) = host_port.strip_prefix('[') {
        return inner.split(']').next();
    }
    host_port.split(':').next()
}

/// `http(s)://host[:port]` with no user, query or fragment; the paths are made by code.
fn service_url(
    get: &dyn Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<Option<String>, ConfigError> {
    let Some(text) = present(get(name)) else {
        return Ok(None);
    };
    let trimmed = text.trim().trim_end_matches('/');
    let scheme_ok = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let plain =
        !trimmed.contains(['@', '?', '#']) && host_of(trimmed).is_some_and(|h| !h.is_empty());
    if scheme_ok && plain {
        Ok(Some(trimmed.to_owned()))
    } else {
        Err(ConfigError::Invalid(name))
    }
}

/// An unset internal key is accepted only on a loopback bind (development: the fixed
/// development key).
pub fn resolve_internal_key(
    config: &mut Config,
    bind: SocketAddr,
) -> Result<InternalKey, ConfigError> {
    match config.internal_key.take() {
        Some(key) => Ok(key),
        None if bind.ip().is_loopback() => Ok(InternalKey::development()),
        None => Err(ConfigError::RequiredOnOpenBind(INTERNAL_KEY_VAR)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn config(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(&move |name| map.get(name).cloned())
    }

    const URL: (&str, &str) = (
        DATABASE_URL_VAR,
        "postgres://learning:secret-x@127.0.0.1/db",
    );

    #[test]
    fn f09_r01_config_names_the_variable() {
        let missing = config(&[]).err();
        assert_eq!(missing, Some(ConfigError::Missing(DATABASE_URL_VAR)));
        let text = missing.map(|e| e.to_string()).unwrap_or_default();
        assert!(text.contains(DATABASE_URL_VAR));
        let bad = config(&[URL, (INTERNAL_KEY_VAR, "not base64 at all!")]).err();
        assert_eq!(bad, Some(ConfigError::Invalid(INTERNAL_KEY_VAR)));
        let text = bad.map(|e| e.to_string()).unwrap_or_default();
        assert!(!text.contains("not base64"));
        assert!(config(&[URL]).is_ok());
    }

    #[test]
    fn f09_r01_internal_key_may_be_unset_on_loopback_only() {
        let loopback: SocketAddr = "127.0.0.1:8084".parse().unwrap();
        let open: SocketAddr = "0.0.0.0:8084".parse().unwrap();
        let mut dev = config(&[URL]).unwrap();
        assert!(resolve_internal_key(&mut dev, loopback).is_ok());
        let mut exposed = config(&[URL]).unwrap();
        assert_eq!(
            resolve_internal_key(&mut exposed, open).err(),
            Some(ConfigError::RequiredOnOpenBind(INTERNAL_KEY_VAR))
        );
    }

    #[test]
    fn f02_r18_service_urls_are_optional_and_checked_without_echoing_them() {
        let none = config(&[URL]).unwrap();
        assert_eq!((none.practice_url, none.content_url), (None, None));
        let both = config(&[
            URL,
            (PRACTICE_URL_VAR, "http://127.0.0.1:8183/"),
            (CONTENT_URL_VAR, "https://content.internal:8082"),
        ])
        .unwrap();
        assert_eq!(both.practice_url.as_deref(), Some("http://127.0.0.1:8183"));
        assert_eq!(
            both.content_url.as_deref(),
            Some("https://content.internal:8082")
        );
        for bad in ["ftp://x", "http://u:p@host", "http://host?x=1", "http://"] {
            let error = config(&[URL, (PRACTICE_URL_VAR, bad)]).err();
            assert_eq!(error, Some(ConfigError::Invalid(PRACTICE_URL_VAR)), "{bad}");
            assert!(
                !error
                    .map(|e| e.to_string())
                    .unwrap_or_default()
                    .contains(bad)
            );
        }
    }

    #[test]
    fn f03_r20_ai_media_url_and_the_wait_are_optional_and_checked() {
        let none = config(&[URL]).unwrap();
        assert_eq!(none.ai_media_url, None);
        assert_eq!(none.translate_wait_seconds, DEFAULT_TRANSLATE_WAIT_SECONDS);
        let set = config(&[
            URL,
            (AI_MEDIA_URL_VAR, "http://127.0.0.1:8185/"),
            (TRANSLATE_WAIT_VAR, "3"),
        ])
        .unwrap();
        assert_eq!(set.ai_media_url.as_deref(), Some("http://127.0.0.1:8185"));
        assert_eq!(set.translate_wait_seconds, 3);
        for bad in ["0", "61", "-1", "soon", "1.5"] {
            let error = config(&[URL, (TRANSLATE_WAIT_VAR, bad)]).err();
            assert_eq!(
                error,
                Some(ConfigError::Invalid(TRANSLATE_WAIT_VAR)),
                "{bad}"
            );
        }
        for ok in ["1", "60"] {
            assert!(config(&[URL, (TRANSLATE_WAIT_VAR, ok)]).is_ok(), "{ok}");
        }
        let error = config(&[URL, (AI_MEDIA_URL_VAR, "http://u:p@host")]).err();
        assert_eq!(error, Some(ConfigError::Invalid(AI_MEDIA_URL_VAR)));
    }

    #[test]
    fn f10_r02_identity_url_is_optional_and_checked_without_echoing_it() {
        assert_eq!(config(&[URL]).unwrap().identity_url, None);
        let set = config(&[URL, (IDENTITY_URL_VAR, "http://127.0.0.1:8181/")]).unwrap();
        assert_eq!(set.identity_url.as_deref(), Some("http://127.0.0.1:8181"));
        let error = config(&[URL, (IDENTITY_URL_VAR, "http://u:p@host")]).err();
        assert_eq!(error, Some(ConfigError::Invalid(IDENTITY_URL_VAR)));
    }

    #[test]
    fn f09_r01_apply_sweep_is_optional_and_checked() {
        assert_eq!(
            config(&[URL]).unwrap().apply_sweep_ms,
            DEFAULT_APPLY_SWEEP_MS
        );
        assert_eq!(
            config(&[URL, (APPLY_SWEEP_VAR, "50")])
                .unwrap()
                .apply_sweep_ms,
            50
        );
        for bad in ["49", "60001", "-1", "fast", "1.5"] {
            assert_eq!(
                config(&[URL, (APPLY_SWEEP_VAR, bad)]).err(),
                Some(ConfigError::Invalid(APPLY_SWEEP_VAR)),
                "{bad}"
            );
        }
    }

    #[test]
    fn f07_r05_youglish_is_allowed_unless_switched_off() {
        assert!(config(&[URL]).unwrap().youglish_allowed);
        assert!(
            config(&[URL, (YOUGLISH_VAR, "true")])
                .unwrap()
                .youglish_allowed
        );
        assert!(
            !config(&[URL, (YOUGLISH_VAR, "false")])
                .unwrap()
                .youglish_allowed
        );
        for bad in ["0", "no", "False"] {
            assert_eq!(
                config(&[URL, (YOUGLISH_VAR, bad)]).err(),
                Some(ConfigError::Invalid(YOUGLISH_VAR)),
                "{bad}"
            );
        }
    }

    #[test]
    fn f09_r01_nats_url_is_optional() {
        assert_eq!(config(&[URL]).unwrap().nats_url, None);
        let on = config(&[URL, (NATS_URL_VAR, "nats://127.0.0.1:4222")]).unwrap();
        assert_eq!(on.nats_url.as_deref(), Some("nats://127.0.0.1:4222"));
    }
}
