//! Settings from environment variables. Errors name the variable, never its value.

use std::net::SocketAddr;
use std::time::Duration;

use common::auth::InternalKey;

use crate::domain::limits::{DEFAULT_PART_BYTES, MAX_PART_BYTES, MIN_PART_BYTES};
use crate::store::objects::S3Settings;

pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
pub const DATABASE_ADMIN_URL_VAR: &str = "DATABASE_ADMIN_URL";
pub const INTERNAL_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const NATS_URL_VAR: &str = "NATS_URL";
pub const S3_ENDPOINT_VAR: &str = "S3_ENDPOINT";
pub const S3_BUCKET_VAR: &str = "S3_BUCKET";
pub const S3_REGION_VAR: &str = "S3_REGION";
pub const S3_ACCESS_KEY_ID_VAR: &str = "S3_ACCESS_KEY_ID";
pub const S3_SECRET_ACCESS_KEY_VAR: &str = "S3_SECRET_ACCESS_KEY";
pub const PART_SIZE_VAR: &str = "UPLOAD_PART_SIZE_BYTES";
pub const AI_MEDIA_URL_VAR: &str = "AI_MEDIA_URL";
pub const DRIVER_POLL_VAR: &str = "IMPORT_DRIVER_POLL_MS";
pub const JOB_WAIT_VAR: &str = "IMPORT_JOB_WAIT_SECS";

const DEFAULT_DRIVER_POLL_MS: u64 = 1_000;
const DRIVER_POLL_RANGE: std::ops::RangeInclusive<u64> = 100..=60_000;
const DEFAULT_JOB_WAIT_SECS: u64 = 3_600;

const DEFAULT_REGION: &str = "us-east-1";
const LOCAL_ACCESS_KEY: &str = "s3mock";
const LOCAL_SECRET_KEY: &str = "s3mock";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not valid")]
    Invalid(&'static str),
    #[error("{0} must be set when the file store is not on this machine")]
    RequiredOffLoopback(&'static str),
    #[error("{0} must be set when the service does not listen on loopback only")]
    RequiredOnOpenBind(&'static str),
}

/// Settings of the file store as read; the keys may still be missing.
pub struct S3Config {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    access_key_id: Option<String>,
    secret_access_key: Option<String>,
}

pub struct Config {
    pub database_url: String,
    pub database_admin_url: Option<String>,
    pub internal_key: Option<InternalKey>,
    pub nats_url: Option<String>,
    pub s3: S3Config,
    pub part_size_bytes: u64,
    /// Where `ai-media` is. Without it the import driver does not run and imports wait.
    pub ai_media_url: Option<String>,
    pub driver_poll: Duration,
    pub job_wait: Duration,
}

fn present(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

/// The host of `http(s)://host[:port]/...`, without brackets.
pub(crate) fn host_of(url: &str) -> Option<&str> {
    let authority = url.split_once("://")?.1.split('/').next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    if let Some(inner) = host_port.strip_prefix('[') {
        return inner.split(']').next();
    }
    host_port.split(':').next()
}

pub(crate) fn is_loopback_url(url: &str) -> bool {
    host_of(url).is_some_and(|host| {
        host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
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
        let endpoint =
            present(get(S3_ENDPOINT_VAR)).ok_or(ConfigError::Missing(S3_ENDPOINT_VAR))?;
        if !(endpoint.starts_with("http://") || endpoint.starts_with("https://"))
            || host_of(&endpoint).is_none_or(str::is_empty)
        {
            return Err(ConfigError::Invalid(S3_ENDPOINT_VAR));
        }
        let bucket = present(get(S3_BUCKET_VAR)).ok_or(ConfigError::Missing(S3_BUCKET_VAR))?;
        let part_size_bytes = match present(get(PART_SIZE_VAR)) {
            None => DEFAULT_PART_BYTES,
            Some(text) => text
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|size| (MIN_PART_BYTES..=MAX_PART_BYTES).contains(size))
                .ok_or(ConfigError::Invalid(PART_SIZE_VAR))?,
        };
        Ok(Self {
            database_url,
            database_admin_url: present(get(DATABASE_ADMIN_URL_VAR)),
            internal_key,
            nats_url: present(get(NATS_URL_VAR)),
            s3: S3Config {
                endpoint,
                bucket,
                region: present(get(S3_REGION_VAR)).unwrap_or_else(|| DEFAULT_REGION.to_owned()),
                access_key_id: present(get(S3_ACCESS_KEY_ID_VAR)),
                secret_access_key: present(get(S3_SECRET_ACCESS_KEY_VAR)),
            },
            part_size_bytes,
            ai_media_url: ai_media_url(get)?,
            driver_poll: Duration::from_millis(bounded(
                get,
                DRIVER_POLL_VAR,
                DEFAULT_DRIVER_POLL_MS,
                &DRIVER_POLL_RANGE,
            )?),
            job_wait: Duration::from_secs(bounded(
                get,
                JOB_WAIT_VAR,
                DEFAULT_JOB_WAIT_SECS,
                &(60..=86_400),
            )?),
        })
    }
}

fn bounded(
    get: &dyn Fn(&str) -> Option<String>,
    name: &'static str,
    default: u64,
    range: &std::ops::RangeInclusive<u64>,
) -> Result<u64, ConfigError> {
    match present(get(name)) {
        None => Ok(default),
        Some(text) => text
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|value| range.contains(value))
            .ok_or(ConfigError::Invalid(name)),
    }
}

/// `http(s)://host[:port]` with no user, query or fragment; the paths are made by code.
fn ai_media_url(get: &dyn Fn(&str) -> Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(text) = present(get(AI_MEDIA_URL_VAR)) else {
        return Ok(None);
    };
    let trimmed = text.trim().trim_end_matches('/');
    let scheme_ok = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let plain =
        !trimmed.contains(['@', '?', '#']) && host_of(trimmed).is_some_and(|h| !h.is_empty());
    if scheme_ok && plain {
        Ok(Some(trimmed.to_owned()))
    } else {
        Err(ConfigError::Invalid(AI_MEDIA_URL_VAR))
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

/// The file store's keys. Unset keys default to the local mock's only when the endpoint is on
/// this machine.
pub fn resolve_s3(config: &S3Config) -> Result<S3Settings, ConfigError> {
    let local = is_loopback_url(&config.endpoint);
    let pick = |value: &Option<String>, name: &'static str, default: &str| match value {
        Some(text) => Ok(text.clone()),
        None if local => Ok(default.to_owned()),
        None => Err(ConfigError::RequiredOffLoopback(name)),
    };
    Ok(S3Settings {
        endpoint: config.endpoint.clone(),
        bucket: config.bucket.clone(),
        region: config.region.clone(),
        access_key_id: pick(
            &config.access_key_id,
            S3_ACCESS_KEY_ID_VAR,
            LOCAL_ACCESS_KEY,
        )?,
        secret_access_key: pick(
            &config.secret_access_key,
            S3_SECRET_ACCESS_KEY_VAR,
            LOCAL_SECRET_KEY,
        )?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    fn config(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::from_lookup(&lookup(pairs))
    }

    const URL: (&str, &str) = (DATABASE_URL_VAR, "postgres://content:x@127.0.0.1/db");
    const ENDPOINT: (&str, &str) = (S3_ENDPOINT_VAR, "http://127.0.0.1:9090");
    const BUCKET: (&str, &str) = (S3_BUCKET_VAR, "uploads");

    #[test]
    fn required_variables_are_named() {
        assert_eq!(
            config(&[]).err(),
            Some(ConfigError::Missing(DATABASE_URL_VAR))
        );
        assert_eq!(
            config(&[URL]).err(),
            Some(ConfigError::Missing(S3_ENDPOINT_VAR))
        );
        assert_eq!(
            config(&[URL, ENDPOINT]).err(),
            Some(ConfigError::Missing(S3_BUCKET_VAR))
        );
        assert_eq!(
            config(&[URL, (S3_ENDPOINT_VAR, "files.example"), BUCKET]).err(),
            Some(ConfigError::Invalid(S3_ENDPOINT_VAR))
        );
    }

    #[test]
    fn part_size_has_a_default_and_a_minimum() {
        let ok = config(&[URL, ENDPOINT, BUCKET]).unwrap();
        assert_eq!(ok.part_size_bytes, 8 * 1_048_576);
        assert_eq!(ok.s3.region, "us-east-1");
        for bad in ["5242879", "abc", "0"] {
            assert_eq!(
                config(&[URL, ENDPOINT, BUCKET, (PART_SIZE_VAR, bad)]).err(),
                Some(ConfigError::Invalid(PART_SIZE_VAR)),
                "{bad}"
            );
        }
        let small = config(&[URL, ENDPOINT, BUCKET, (PART_SIZE_VAR, "5242880")]).unwrap();
        assert_eq!(small.part_size_bytes, 5 * 1_048_576);
    }

    #[test]
    fn keys_default_to_the_mock_only_on_this_machine() {
        let local = config(&[URL, ENDPOINT, BUCKET]).unwrap();
        let settings = resolve_s3(&local.s3).unwrap();
        assert_eq!(settings.access_key_id, "s3mock");
        let remote =
            config(&[URL, (S3_ENDPOINT_VAR, "https://abc.r2.example.com"), BUCKET]).unwrap();
        assert_eq!(
            resolve_s3(&remote.s3).err(),
            Some(ConfigError::RequiredOffLoopback(S3_ACCESS_KEY_ID_VAR))
        );
        let keyed = config(&[
            URL,
            (S3_ENDPOINT_VAR, "https://abc.r2.example.com"),
            BUCKET,
            (S3_ACCESS_KEY_ID_VAR, "id"),
            (S3_SECRET_ACCESS_KEY_VAR, "secret"),
        ])
        .unwrap();
        assert_eq!(resolve_s3(&keyed.s3).unwrap().secret_access_key, "secret");
    }

    #[test]
    fn the_internal_key_may_be_unset_on_loopback_only() {
        let loopback: SocketAddr = "127.0.0.1:8082".parse().unwrap();
        let open: SocketAddr = "0.0.0.0:8082".parse().unwrap();
        let mut dev = config(&[URL, ENDPOINT, BUCKET]).unwrap();
        assert!(resolve_internal_key(&mut dev, loopback).is_ok());
        let mut exposed = config(&[URL, ENDPOINT, BUCKET]).unwrap();
        assert_eq!(
            resolve_internal_key(&mut exposed, open).err(),
            Some(ConfigError::RequiredOnOpenBind(INTERNAL_KEY_VAR))
        );
    }

    #[test]
    fn f01_r26_driver_is_off_without_ai_media_url() {
        let off = config(&[URL, ENDPOINT, BUCKET]).unwrap();
        assert_eq!(off.ai_media_url, None);
        assert_eq!(off.driver_poll, Duration::from_millis(1000));
        assert_eq!(off.job_wait, Duration::from_secs(3600));
        let on = config(&[
            URL,
            ENDPOINT,
            BUCKET,
            (AI_MEDIA_URL_VAR, "http://127.0.0.1:8185/"),
        ])
        .unwrap();
        assert_eq!(on.ai_media_url.as_deref(), Some("http://127.0.0.1:8185"));
        for bad in [
            "127.0.0.1:8185",
            "ftp://x",
            "http://u:p@host",
            "http://host/?a=1",
            "http://",
        ] {
            assert_eq!(
                config(&[URL, ENDPOINT, BUCKET, (AI_MEDIA_URL_VAR, bad)]).err(),
                Some(ConfigError::Invalid(AI_MEDIA_URL_VAR)),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_driver_settings_have_bounds() {
        for (name, bad) in [
            (DRIVER_POLL_VAR, "99"),
            (DRIVER_POLL_VAR, "60001"),
            (JOB_WAIT_VAR, "x"),
            (JOB_WAIT_VAR, "10"),
        ] {
            assert_eq!(
                config(&[URL, ENDPOINT, BUCKET, (name, bad)]).err(),
                Some(ConfigError::Invalid(name)),
                "{name}={bad}"
            );
        }
        let tuned = config(&[
            URL,
            ENDPOINT,
            BUCKET,
            (DRIVER_POLL_VAR, "250"),
            (JOB_WAIT_VAR, "120"),
        ])
        .unwrap();
        assert_eq!(tuned.driver_poll, Duration::from_millis(250));
        assert_eq!(tuned.job_wait, Duration::from_secs(120));
    }

    #[test]
    fn hosts_are_read_from_urls() {
        assert_eq!(host_of("http://127.0.0.1:9090/x"), Some("127.0.0.1"));
        assert_eq!(
            host_of("https://u:p@files.example.com"),
            Some("files.example.com")
        );
        assert_eq!(host_of("http://[::1]:9000"), Some("::1"));
        assert!(is_loopback_url("http://localhost:9090"));
        assert!(!is_loopback_url("https://files.example.com"));
    }
}
