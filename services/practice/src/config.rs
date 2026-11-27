//! Settings from environment variables. Errors name the variable, never its value.

use std::net::SocketAddr;

use common::auth::InternalKey;

pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
pub const DATABASE_ADMIN_URL_VAR: &str = "DATABASE_ADMIN_URL";
pub const INTERNAL_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const CONTENT_URL_VAR: &str = "CONTENT_URL";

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
    /// Where `content` is. Without it no attempt can be created.
    pub content_url: Option<String>,
}

fn present(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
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
            content_url: content_url(get)?,
        })
    }
}

/// `http(s)://host[:port]` with no user, query or fragment; the paths are made by code.
fn content_url(get: &dyn Fn(&str) -> Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(text) = present(get(CONTENT_URL_VAR)) else {
        return Ok(None);
    };
    let trimmed = text.trim().trim_end_matches('/');
    let scheme_ok = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let plain =
        !trimmed.contains(['@', '?', '#']) && host_of(trimmed).is_some_and(|h| !h.is_empty());
    if scheme_ok && plain {
        Ok(Some(trimmed.to_owned()))
    } else {
        Err(ConfigError::Invalid(CONTENT_URL_VAR))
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

    const URL: (&str, &str) = (DATABASE_URL_VAR, "postgres://practice:x@127.0.0.1/db");

    #[test]
    fn the_database_url_is_required_and_named() {
        assert_eq!(
            config(&[]).err(),
            Some(ConfigError::Missing(DATABASE_URL_VAR))
        );
        assert!(config(&[URL]).is_ok());
    }

    #[test]
    fn the_content_url_is_checked_and_trimmed() {
        let on = config(&[URL, (CONTENT_URL_VAR, "http://127.0.0.1:8182/")]).unwrap();
        assert_eq!(on.content_url.as_deref(), Some("http://127.0.0.1:8182"));
        assert_eq!(config(&[URL]).unwrap().content_url, None);
        for bad in [
            "127.0.0.1:8182",
            "ftp://x",
            "http://u:p@host",
            "http://host/?a=1",
        ] {
            assert_eq!(
                config(&[URL, (CONTENT_URL_VAR, bad)]).err(),
                Some(ConfigError::Invalid(CONTENT_URL_VAR)),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_internal_key_may_be_unset_on_loopback_only() {
        let loopback: SocketAddr = "127.0.0.1:8083".parse().unwrap();
        let open: SocketAddr = "0.0.0.0:8083".parse().unwrap();
        let mut dev = config(&[URL]).unwrap();
        assert!(resolve_internal_key(&mut dev, loopback).is_ok());
        let mut exposed = config(&[URL]).unwrap();
        assert_eq!(
            resolve_internal_key(&mut exposed, open).err(),
            Some(ConfigError::RequiredOnOpenBind(INTERNAL_KEY_VAR))
        );
    }
}
