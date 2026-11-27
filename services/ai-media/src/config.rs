//! Settings from environment variables. Errors name the variable, never its value. A key is a
//! [`Secret`]: `Debug` prints `***`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use common::auth::InternalKey;

use crate::adapters::claude::{ClaudeSettings, DEFAULT_BASE_URL, check_base_url};
use crate::adapters::whisper_local::WhisperSettings;
use crate::adapters::{LiveSettings, Mode};
use crate::secret::Secret;
use crate::worker::WorkerSettings;

pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
pub const DATABASE_ADMIN_URL_VAR: &str = "DATABASE_ADMIN_URL";
pub const INTERNAL_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const NATS_URL_VAR: &str = "NATS_URL";
pub const MODE_VAR: &str = "AI_MEDIA_MODE";
pub const PROFILES_FILE_VAR: &str = "AI_PROFILES_FILE";
pub const ANTHROPIC_KEY_VAR: &str = "ANTHROPIC_API_KEY";
pub const ANTHROPIC_URL_VAR: &str = "ANTHROPIC_BASE_URL";
pub const WORKERS_VAR: &str = "JOB_WORKERS";
pub const POLL_VAR: &str = "JOB_POLL_MS";
pub const LEASE_VAR: &str = "JOB_LEASE_SECS";
pub const RETRY_DELAYS_VAR: &str = "JOB_RETRY_DELAYS_MS";
/// A program and fixed arguments split on white space; quotes are not understood.
pub const WHISPER_COMMAND_VAR: &str = "WHISPER_COMMAND";
pub const WHISPER_MODELS_VAR: &str = "WHISPER_MODELS_DIR";
pub const STT_TIMEOUT_VAR: &str = "STT_TIMEOUT_SECS";
pub const LLM_TIMEOUT_VAR: &str = "LLM_TIMEOUT_SECS";

const DEFAULT_WORKERS: usize = 2;
const MAX_WORKERS: usize = 64;
const DEFAULT_POLL_MS: u64 = 1_000;
const DEFAULT_LEASE_SECS: u64 = 600;
const DEFAULT_RETRY_DELAYS_MS: [u64; 2] = [5_000, 30_000];
const DEFAULT_STT_TIMEOUT_SECS: u64 = 900;
const DEFAULT_LLM_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not valid")]
    Invalid(&'static str),
    #[error("{0} must be set when the service does not listen on loopback only")]
    RequiredOnOpenBind(&'static str),
    #[error("{0} must be set in live mode")]
    RequiredInLive(&'static str),
    #[error("{0} names a host that is not allowed")]
    HostNotAllowed(&'static str),
}

pub struct Config {
    pub database_url: String,
    pub database_admin_url: Option<String>,
    pub internal_key: Option<InternalKey>,
    pub nats_url: Option<String>,
    pub mode: Mode,
    pub profiles_file: Option<PathBuf>,
    pub anthropic_key: Option<Secret>,
    pub anthropic_base_url: String,
    pub workers: usize,
    pub poll: Duration,
    pub lease: Duration,
    pub retry_delays: Vec<Duration>,
    pub whisper_command: Option<String>,
    pub whisper_models_dir: Option<PathBuf>,
    pub stt_timeout: Duration,
    pub llm_timeout: Duration,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"***")
            .field(
                "database_admin_url",
                &self.database_admin_url.as_ref().map(|_| "***"),
            )
            .field("internal_key", &self.internal_key.as_ref().map(|_| "***"))
            .field("nats_url", &self.nats_url)
            .field("mode", &self.mode)
            .field("profiles_file", &self.profiles_file)
            .field("anthropic_key", &self.anthropic_key)
            .field("anthropic_base_url", &self.anthropic_base_url)
            .field("workers", &self.workers)
            .field("poll", &self.poll)
            .field("lease", &self.lease)
            .field("retry_delays", &self.retry_delays)
            .field("whisper_command", &self.whisper_command)
            .field("whisper_models_dir", &self.whisper_models_dir)
            .field("stt_timeout", &self.stt_timeout)
            .field("llm_timeout", &self.llm_timeout)
            .finish()
    }
}

fn present(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn number(
    get: &dyn Fn(&str) -> Option<String>,
    name: &'static str,
    default: u64,
) -> Result<u64, ConfigError> {
    match present(get(name)) {
        None => Ok(default),
        Some(text) => text
            .trim()
            .parse::<u64>()
            .map_err(|_| ConfigError::Invalid(name)),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    pub fn from_lookup(get: &dyn Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mode = match present(get(MODE_VAR)).as_deref() {
            None | Some("fake") => Mode::Fake,
            Some("live") => Mode::Live,
            Some(_) => return Err(ConfigError::Invalid(MODE_VAR)),
        };
        let anthropic_base_url =
            present(get(ANTHROPIC_URL_VAR)).unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
        if mode == Mode::Live && check_base_url(&anthropic_base_url).is_err() {
            return Err(ConfigError::HostNotAllowed(ANTHROPIC_URL_VAR));
        }
        let database_url =
            present(get(DATABASE_URL_VAR)).ok_or(ConfigError::Missing(DATABASE_URL_VAR))?;
        let internal_key = match present(get(INTERNAL_KEY_VAR)) {
            None => None,
            Some(text) => Some(
                InternalKey::from_base64(&text)
                    .map_err(|_| ConfigError::Invalid(INTERNAL_KEY_VAR))?,
            ),
        };
        let workers = usize::try_from(number(get, WORKERS_VAR, DEFAULT_WORKERS as u64)?)
            .ok()
            .filter(|count| (1..=MAX_WORKERS).contains(count))
            .ok_or(ConfigError::Invalid(WORKERS_VAR))?;
        let retry_delays = match present(get(RETRY_DELAYS_VAR)) {
            None => DEFAULT_RETRY_DELAYS_MS.to_vec(),
            Some(text) => text
                .split(',')
                .map(|part| part.trim().parse::<u64>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| ConfigError::Invalid(RETRY_DELAYS_VAR))?,
        }
        .into_iter()
        .map(Duration::from_millis)
        .collect();
        let lease_secs = number(get, LEASE_VAR, DEFAULT_LEASE_SECS)?;
        if lease_secs == 0 {
            return Err(ConfigError::Invalid(LEASE_VAR));
        }
        let config = Self {
            database_url,
            database_admin_url: present(get(DATABASE_ADMIN_URL_VAR)),
            internal_key,
            nats_url: present(get(NATS_URL_VAR)),
            mode,
            profiles_file: present(get(PROFILES_FILE_VAR)).map(PathBuf::from),
            anthropic_key: present(get(ANTHROPIC_KEY_VAR)).map(Secret::new),
            anthropic_base_url,
            workers,
            poll: Duration::from_millis(number(get, POLL_VAR, DEFAULT_POLL_MS)?.max(1)),
            lease: Duration::from_secs(lease_secs),
            retry_delays,
            whisper_command: present(get(WHISPER_COMMAND_VAR)),
            whisper_models_dir: present(get(WHISPER_MODELS_VAR)).map(PathBuf::from),
            stt_timeout: Duration::from_secs(number(
                get,
                STT_TIMEOUT_VAR,
                DEFAULT_STT_TIMEOUT_SECS,
            )?),
            llm_timeout: Duration::from_secs(number(
                get,
                LLM_TIMEOUT_VAR,
                DEFAULT_LLM_TIMEOUT_SECS,
            )?),
        };
        if config.mode == Mode::Live {
            if config.anthropic_key.is_none() {
                return Err(ConfigError::RequiredInLive(ANTHROPIC_KEY_VAR));
            }
            if config.whisper_command.is_none() {
                return Err(ConfigError::RequiredInLive(WHISPER_COMMAND_VAR));
            }
            if config.whisper_models_dir.is_none() {
                return Err(ConfigError::RequiredInLive(WHISPER_MODELS_VAR));
            }
        }
        Ok(config)
    }

    pub fn worker_settings(&self) -> WorkerSettings {
        WorkerSettings {
            lease: self.lease,
            retry_delays: self.retry_delays.clone(),
            poll: self.poll,
        }
    }

    /// What live mode needs; nothing is built from it in fake mode.
    pub fn live_settings(&self) -> LiveSettings {
        LiveSettings {
            claude: self.anthropic_key.clone().map(|api_key| ClaudeSettings {
                api_key,
                base_url: self.anthropic_base_url.clone(),
                timeout: self.llm_timeout,
            }),
            whisper: match (&self.whisper_command, &self.whisper_models_dir) {
                (Some(command), Some(models_dir)) => Some(WhisperSettings {
                    command: command.clone(),
                    models_dir: models_dir.clone(),
                    timeout: self.stt_timeout,
                }),
                _ => None,
            },
        }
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
        "postgres://ai_media:pw-SECRET@127.0.0.1/db",
    );
    const KEY: &str = "sk-ant-TOPSECRET-123";

    #[test]
    fn defaults_follow_the_documented_values() {
        let config = config(&[URL]).unwrap();
        assert_eq!(config.mode, Mode::Fake);
        assert_eq!(config.workers, 2);
        assert_eq!(config.poll, Duration::from_millis(1000));
        assert_eq!(config.lease, Duration::from_secs(600));
        assert_eq!(
            config.retry_delays,
            [Duration::from_secs(5), Duration::from_secs(30)]
        );
        assert_eq!(config.stt_timeout, Duration::from_secs(900));
        assert_eq!(config.llm_timeout, Duration::from_secs(120));
        assert_eq!(config.anthropic_base_url, "https://api.anthropic.com");
    }

    #[test]
    fn bad_values_name_the_variable() {
        assert_eq!(
            config(&[]).err(),
            Some(ConfigError::Missing(DATABASE_URL_VAR))
        );
        for (name, value) in [
            (MODE_VAR, "maybe"),
            (WORKERS_VAR, "0"),
            (LEASE_VAR, "0"),
            (POLL_VAR, "x"),
            (RETRY_DELAYS_VAR, "5,x"),
        ] {
            let error = config(&[URL, (name, value)]).err();
            assert!(
                matches!(error, Some(ConfigError::Invalid(found)) if found == name),
                "{name}"
            );
        }
        assert_eq!(
            config(&[URL, (MODE_VAR, "live")]).err(),
            Some(ConfigError::RequiredInLive(ANTHROPIC_KEY_VAR))
        );
    }

    #[test]
    fn f14_r02_api_key_is_not_printed_by_debug_or_error() {
        let config = config(&[URL, (ANTHROPIC_KEY_VAR, KEY)]).unwrap();
        let printed = format!("{config:?}");
        assert!(printed.contains("***"));
        assert!(!printed.contains(KEY) && !printed.contains("pw-SECRET"));
        let live = config.live_settings();
        let printed = format!("{live:?}");
        assert!(!printed.contains(KEY));
        let error = self::config(&[URL, (ANTHROPIC_KEY_VAR, KEY), (MODE_VAR, "live")]).err();
        assert!(!format!("{error:?}").contains(KEY));
    }

    #[test]
    fn the_internal_key_may_be_unset_on_loopback_only() {
        let loopback: SocketAddr = "127.0.0.1:8085".parse().unwrap();
        let open: SocketAddr = "0.0.0.0:8085".parse().unwrap();
        let mut dev = config(&[URL]).unwrap();
        assert!(resolve_internal_key(&mut dev, loopback).is_ok());
        let mut exposed = config(&[URL]).unwrap();
        assert_eq!(
            resolve_internal_key(&mut exposed, open).err(),
            Some(ConfigError::RequiredOnOpenBind(INTERNAL_KEY_VAR))
        );
    }
}
