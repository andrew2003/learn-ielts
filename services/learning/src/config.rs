//! Settings from environment variables. Errors name the variable, never its value.

use std::net::SocketAddr;

use common::auth::InternalKey;

pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
pub const DATABASE_ADMIN_URL_VAR: &str = "DATABASE_ADMIN_URL";
pub const INTERNAL_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const NATS_URL_VAR: &str = "NATS_URL";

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
        })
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
    fn f09_r01_nats_url_is_optional() {
        assert_eq!(config(&[URL]).unwrap().nats_url, None);
        let on = config(&[URL, (NATS_URL_VAR, "nats://127.0.0.1:4222")]).unwrap();
        assert_eq!(on.nats_url.as_deref(), Some("nats://127.0.0.1:4222"));
    }
}
