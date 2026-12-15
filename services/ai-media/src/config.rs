//! Settings from environment variables. Errors name the variable, never its value. A key is a
//! [`Secret`]: `Debug` prints `***`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use common::auth::InternalKey;

use crate::adapters::claude::{ClaudeSettings, DEFAULT_BASE_URL, check_base_url};
use crate::adapters::object_store::S3Settings;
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
pub const CONTENT_URL_VAR: &str = "CONTENT_URL";
pub const S3_ENDPOINT_VAR: &str = "S3_ENDPOINT";
pub const S3_BUCKET_VAR: &str = "S3_BUCKET";
pub const S3_REGION_VAR: &str = "S3_REGION";
pub const S3_ACCESS_KEY_ID_VAR: &str = "S3_ACCESS_KEY_ID";
pub const S3_SECRET_ACCESS_KEY_VAR: &str = "S3_SECRET_ACCESS_KEY";
pub const FILE_WORKERS_VAR: &str = "FILE_WORKERS";
pub const FILE_JOB_TIMEOUT_VAR: &str = "FILE_JOB_TIMEOUT_SECS";
pub const FILE_MEMORY_VAR: &str = "FILE_MEMORY_MB";
pub const FILE_CPUS_VAR: &str = "FILE_CPUS";
pub const FILE_PIDS_VAR: &str = "FILE_PIDS";
pub const FILE_MAX_PDF_VAR: &str = "FILE_MAX_PDF_MB";
pub const FILE_MAX_PAGES_VAR: &str = "FILE_MAX_PAGES";
pub const FILE_MAX_PAGE_POINTS_VAR: &str = "FILE_MAX_PAGE_POINTS";
pub const FILE_MAX_OUTPUT_VAR: &str = "FILE_MAX_OUTPUT_MB";
pub const FILE_SANDBOX_IMAGE_VAR: &str = "FILE_SANDBOX_IMAGE";
pub const SANDBOX_DOCKER_VAR: &str = "SANDBOX_DOCKER";
pub const SANDBOX_TMP_VAR: &str = "SANDBOX_TMP";
pub const CLAMD_ADDR_VAR: &str = "CLAMD_ADDR";
pub const SCAN_REQUIRED_VAR: &str = "SCAN_REQUIRED";

const DEFAULT_WORKERS: usize = 2;
const MAX_WORKERS: usize = 64;
const DEFAULT_POLL_MS: u64 = 1_000;
const DEFAULT_LEASE_SECS: u64 = 600;
const DEFAULT_RETRY_DELAYS_MS: [u64; 2] = [5_000, 30_000];
const DEFAULT_STT_TIMEOUT_SECS: u64 = 900;
const DEFAULT_LLM_TIMEOUT_SECS: u64 = 120;
const DEFAULT_REGION: &str = "us-east-1";
const LOCAL_ACCESS_KEY: &str = "s3mock";
const LOCAL_SECRET_KEY: &str = "s3mock";
pub const DEFAULT_SANDBOX_IMAGE: &str = "learn-ielts/file-sandbox:1";
/// The tool stops this long before the container is killed, so it can report a timeout.
pub const TOOL_DEADLINE_MARGIN_SECS: u64 = 10;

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
    #[error("{0} must be set when the file store is not on this machine")]
    RequiredOffLoopback(&'static str),
}

/// Where the shared file store is. The keys default to the local mock's only when the endpoint
/// is on this machine.
#[derive(Debug, Clone)]
pub struct S3Config {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
}

/// The file lane: the sandbox, its limits and the virus scan.
#[derive(Debug, Clone, PartialEq)]
pub struct FileConfig {
    pub workers: usize,
    pub job_timeout: Duration,
    pub memory_mb: u64,
    pub cpus: f64,
    pub pids: u64,
    pub max_pdf_mb: u64,
    pub max_pages: u32,
    pub max_page_points: u32,
    pub max_output_mb: u64,
    pub sandbox_image: String,
    pub docker: String,
    pub tmp_dir: Option<PathBuf>,
    pub clamd_addr: Option<String>,
    pub scan_required: bool,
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
    pub s3: Option<S3Config>,
    /// Where `content` listens, for the kinds that read a draft from it. No trailing slash.
    pub content_url: Option<String>,
    pub file: FileConfig,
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
            .field("s3", &self.s3.as_ref().map(|s3| &s3.bucket))
            .field("content_url", &self.content_url)
            .field("file", &self.file)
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

fn ranged(
    get: &dyn Fn(&str) -> Option<String>,
    name: &'static str,
    default: u64,
    range: std::ops::RangeInclusive<u64>,
) -> Result<u64, ConfigError> {
    Some(number(get, name, default)?)
        .filter(|value| range.contains(value))
        .ok_or(ConfigError::Invalid(name))
}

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

fn is_loopback_url(url: &str) -> bool {
    host_of(url).is_some_and(|host| {
        host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

fn flag(get: &dyn Fn(&str) -> Option<String>, name: &'static str) -> Result<bool, ConfigError> {
    match present(get(name)).as_deref() {
        None | Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(_) => Err(ConfigError::Invalid(name)),
    }
}

fn s3_from(get: &dyn Fn(&str) -> Option<String>) -> Result<Option<S3Config>, ConfigError> {
    let Some(endpoint) = present(get(S3_ENDPOINT_VAR)) else {
        return Ok(None);
    };
    if !(endpoint.starts_with("http://") || endpoint.starts_with("https://"))
        || host_of(&endpoint).is_none_or(str::is_empty)
    {
        return Err(ConfigError::Invalid(S3_ENDPOINT_VAR));
    }
    let bucket = present(get(S3_BUCKET_VAR)).ok_or(ConfigError::Missing(S3_BUCKET_VAR))?;
    Ok(Some(S3Config {
        endpoint,
        bucket,
        region: present(get(S3_REGION_VAR)).unwrap_or_else(|| DEFAULT_REGION.to_owned()),
        access_key_id: present(get(S3_ACCESS_KEY_ID_VAR)),
        secret_access_key: present(get(S3_SECRET_ACCESS_KEY_VAR)),
    }))
}

fn content_url_from(get: &dyn Fn(&str) -> Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(url) = present(get(CONTENT_URL_VAR)) else {
        return Ok(None);
    };
    let url = url.trim().trim_end_matches('/').to_owned();
    if !(url.starts_with("http://") || url.starts_with("https://"))
        || host_of(&url).is_none_or(str::is_empty)
        || url.contains(|c: char| c.is_whitespace() || c == '?' || c == '#')
    {
        return Err(ConfigError::Invalid(CONTENT_URL_VAR));
    }
    Ok(Some(url))
}

fn file_from(get: &dyn Fn(&str) -> Option<String>) -> Result<FileConfig, ConfigError> {
    let cpus = match present(get(FILE_CPUS_VAR)) {
        None => 2.0,
        Some(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0 && *value <= 16.0)
            .ok_or(ConfigError::Invalid(FILE_CPUS_VAR))?,
    };
    let tmp_dir = present(get(SANDBOX_TMP_VAR));
    if tmp_dir
        .as_deref()
        .is_some_and(|dir| dir.contains([':', ',']) || !dir.starts_with('/'))
    {
        return Err(ConfigError::Invalid(SANDBOX_TMP_VAR));
    }
    let clamd_addr = present(get(CLAMD_ADDR_VAR));
    if clamd_addr.as_deref().is_some_and(|addr| {
        addr.rsplit_once(':')
            .is_none_or(|(host, port)| host.is_empty() || port.parse::<u16>().is_err())
    }) {
        return Err(ConfigError::Invalid(CLAMD_ADDR_VAR));
    }
    let to_u32 = |name: &'static str, value: u64| {
        u32::try_from(value).map_err(|_| ConfigError::Invalid(name))
    };
    Ok(FileConfig {
        workers: usize::try_from(ranged(get, FILE_WORKERS_VAR, 1, 1..=4)?)
            .map_err(|_| ConfigError::Invalid(FILE_WORKERS_VAR))?,
        job_timeout: Duration::from_secs(ranged(get, FILE_JOB_TIMEOUT_VAR, 600, 30..=3600)?),
        memory_mb: ranged(get, FILE_MEMORY_VAR, 1024, 128..=16384)?,
        cpus,
        pids: ranged(get, FILE_PIDS_VAR, 128, 16..=4096)?,
        max_pdf_mb: ranged(get, FILE_MAX_PDF_VAR, 200, 1..=1024)?,
        max_pages: to_u32(
            FILE_MAX_PAGES_VAR,
            ranged(get, FILE_MAX_PAGES_VAR, 600, 1..=1000)?,
        )?,
        max_page_points: to_u32(
            FILE_MAX_PAGE_POINTS_VAR,
            ranged(get, FILE_MAX_PAGE_POINTS_VAR, 2000, 100..=14400)?,
        )?,
        max_output_mb: ranged(get, FILE_MAX_OUTPUT_VAR, 1024, 1..=10240)?,
        sandbox_image: present(get(FILE_SANDBOX_IMAGE_VAR))
            .unwrap_or_else(|| DEFAULT_SANDBOX_IMAGE.to_owned()),
        docker: present(get(SANDBOX_DOCKER_VAR)).unwrap_or_else(|| "docker".to_owned()),
        tmp_dir: tmp_dir.map(PathBuf::from),
        clamd_addr,
        scan_required: flag(get, SCAN_REQUIRED_VAR)?,
    })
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
            s3: s3_from(get)?,
            content_url: content_url_from(get)?,
            file: file_from(get)?,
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
    fn f01_r29_config_limits_default_and_range() {
        let config = config(&[URL]).unwrap();
        let file = &config.file;
        assert_eq!(file.workers, 1);
        assert_eq!(file.job_timeout, Duration::from_secs(600));
        assert_eq!(file.memory_mb, 1024);
        assert_eq!(file.cpus, 2.0);
        assert_eq!(file.pids, 128);
        assert_eq!(file.max_pdf_mb, 200);
        assert_eq!(file.max_pages, 600);
        assert_eq!(file.max_page_points, 2000);
        assert_eq!(file.max_output_mb, 1024);
        assert_eq!(file.sandbox_image, "learn-ielts/file-sandbox:1");
        assert_eq!(file.docker, "docker");
        assert!(!file.scan_required && file.clamd_addr.is_none());
        assert!(config.s3.is_none());
        for (name, value) in [
            (FILE_WORKERS_VAR, "9"),
            (FILE_WORKERS_VAR, "0"),
            (FILE_CPUS_VAR, "0"),
            (FILE_CPUS_VAR, "x"),
            (FILE_PIDS_VAR, "1"),
            (FILE_MEMORY_VAR, "1"),
            (FILE_JOB_TIMEOUT_VAR, "5"),
            (FILE_MAX_PDF_VAR, "0"),
            (FILE_MAX_PAGES_VAR, "100000"),
            (FILE_MAX_PAGE_POINTS_VAR, "5"),
            (FILE_MAX_OUTPUT_VAR, "0"),
            (SCAN_REQUIRED_VAR, "maybe"),
            (CLAMD_ADDR_VAR, "no-port"),
            (SANDBOX_TMP_VAR, "relative/dir"),
            (SANDBOX_TMP_VAR, "/tmp/a:b"),
        ] {
            let error = self::config(&[URL, (name, value)]).err();
            assert!(
                matches!(error, Some(ConfigError::Invalid(found)) if found == name),
                "{name}={value}: {error:?}"
            );
        }
    }

    #[test]
    fn f03_r17_content_url_is_trimmed_and_checked() {
        assert_eq!(config(&[URL]).unwrap().content_url, None);
        let set = |value: &str| config(&[URL, (CONTENT_URL_VAR, value)]);
        assert_eq!(
            set(" http://127.0.0.1:8182/ ")
                .unwrap()
                .content_url
                .as_deref(),
            Some("http://127.0.0.1:8182")
        );
        assert_eq!(
            set("https://content.internal")
                .unwrap()
                .content_url
                .as_deref(),
            Some("https://content.internal")
        );
        for bad in [
            "ftp://x",
            "content:8082",
            "http://",
            "http://a b",
            "http://h/?x=1",
        ] {
            let error = set(bad).err();
            assert!(
                matches!(error, Some(ConfigError::Invalid(CONTENT_URL_VAR))),
                "{bad}: {error:?}"
            );
        }
    }

    #[test]
    fn the_file_store_needs_a_bucket_and_keys_off_this_machine() {
        assert_eq!(
            config(&[URL, (S3_ENDPOINT_VAR, "http://127.0.0.1:9090")]).err(),
            Some(ConfigError::Missing(S3_BUCKET_VAR))
        );
        let local = config(&[
            URL,
            (S3_ENDPOINT_VAR, "http://127.0.0.1:9090"),
            (S3_BUCKET_VAR, "b"),
        ])
        .unwrap();
        assert!(resolve_s3(local.s3.as_ref().unwrap()).is_ok());
        let remote = config(&[
            URL,
            (S3_ENDPOINT_VAR, "https://abc.r2.example.com"),
            (S3_BUCKET_VAR, "b"),
        ])
        .unwrap();
        assert_eq!(
            resolve_s3(remote.s3.as_ref().unwrap()).err(),
            Some(ConfigError::RequiredOffLoopback(S3_ACCESS_KEY_ID_VAR))
        );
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
