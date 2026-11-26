//! Settings from environment variables. Errors name the variable, never its value.

use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::auth::InternalKey;

use crate::domain::random::RandomSource;
use crate::keys::{IdentityKeys, KeyError, MASTER_KEY_BYTES};

pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
pub const DATABASE_ADMIN_URL_VAR: &str = "DATABASE_ADMIN_URL";
pub const SECRET_KEY_VAR: &str = "IDENTITY_SECRET_KEY";
pub const INTERNAL_KEY_VAR: &str = "INTERNAL_AUTH_KEY";
pub const SMTP_HOST_VAR: &str = "SMTP_HOST";
pub const SMTP_PORT_VAR: &str = "SMTP_PORT";
pub const SMTP_FROM_VAR: &str = "SMTP_FROM";
pub const NATS_URL_VAR: &str = "NATS_URL";

const DEFAULT_SMTP_HOST: &str = "127.0.0.1";
const DEFAULT_SMTP_PORT: u16 = 1025;
const DEFAULT_SMTP_FROM: &str = "Learn IELTS <no-reply@learn-ielts.local>";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not valid")]
    Invalid(&'static str),
    #[error("{0} must be set when the service does not listen on loopback only")]
    RequiredOffLoopback(&'static str),
    #[error("cannot make keys: {0}")]
    Keys(KeyError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub from: String,
}

pub struct Config {
    pub database_url: String,
    pub database_admin_url: Option<String>,
    pub secret_key: Option<[u8; MASTER_KEY_BYTES]>,
    pub internal_key: Option<InternalKey>,
    pub smtp: SmtpConfig,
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
        let secret_key = match present(get(SECRET_KEY_VAR)) {
            None => None,
            Some(text) => {
                let bytes = STANDARD
                    .decode(text.trim())
                    .map_err(|_| ConfigError::Invalid(SECRET_KEY_VAR))?;
                Some(
                    <[u8; MASTER_KEY_BYTES]>::try_from(bytes.as_slice())
                        .map_err(|_| ConfigError::Invalid(SECRET_KEY_VAR))?,
                )
            }
        };
        let internal_key = match present(get(INTERNAL_KEY_VAR)) {
            None => None,
            Some(text) => Some(
                InternalKey::from_base64(&text)
                    .map_err(|_| ConfigError::Invalid(INTERNAL_KEY_VAR))?,
            ),
        };
        let port = match present(get(SMTP_PORT_VAR)) {
            None => DEFAULT_SMTP_PORT,
            Some(text) => text
                .trim()
                .parse()
                .map_err(|_| ConfigError::Invalid(SMTP_PORT_VAR))?,
        };
        Ok(Self {
            database_url,
            database_admin_url: present(get(DATABASE_ADMIN_URL_VAR)),
            secret_key,
            internal_key,
            smtp: SmtpConfig {
                host: present(get(SMTP_HOST_VAR)).unwrap_or_else(|| DEFAULT_SMTP_HOST.to_owned()),
                port,
                from: present(get(SMTP_FROM_VAR)).unwrap_or_else(|| DEFAULT_SMTP_FROM.to_owned()),
            },
            nats_url: present(get(NATS_URL_VAR)),
        })
    }
}

/// What the start-up decided about the two keys, so it can warn without knowing the keys.
pub struct ResolvedKeys {
    pub identity: IdentityKeys,
    pub internal: InternalKey,
    pub identity_key_is_temporary: bool,
}

/// An unset key is accepted only on a loopback bind (development): the secret key is then made
/// at random for this run and the internal key is the fixed development key.
pub fn resolve_keys(
    config: &mut Config,
    bind: SocketAddr,
    random: &dyn RandomSource,
) -> Result<ResolvedKeys, ConfigError> {
    let loopback = bind.ip().is_loopback();
    let (identity, temporary) = match config.secret_key {
        Some(master) => (
            IdentityKeys::from_master(&master).map_err(ConfigError::Keys)?,
            false,
        ),
        None if loopback => (
            IdentityKeys::random(random).map_err(ConfigError::Keys)?,
            true,
        ),
        None => return Err(ConfigError::RequiredOffLoopback(SECRET_KEY_VAR)),
    };
    let internal = match config.internal_key.take() {
        Some(key) => key,
        None if loopback => InternalKey::development(),
        None => return Err(ConfigError::RequiredOffLoopback(INTERNAL_KEY_VAR)),
    };
    Ok(ResolvedKeys {
        identity,
        internal,
        identity_key_is_temporary: temporary,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::domain::random::SystemRandom;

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

    const URL: (&str, &str) = (DATABASE_URL_VAR, "postgres://identity:x@127.0.0.1/db");

    #[test]
    fn database_url_is_required() {
        assert_eq!(
            config(&[]).err(),
            Some(ConfigError::Missing(DATABASE_URL_VAR))
        );
        assert_eq!(
            config(&[(DATABASE_URL_VAR, "  ")]).err(),
            Some(ConfigError::Missing(DATABASE_URL_VAR))
        );
    }

    #[test]
    fn defaults_point_at_the_local_mailbox() {
        let config = config(&[URL]).unwrap();
        assert_eq!(config.smtp.host, "127.0.0.1");
        assert_eq!(config.smtp.port, 1025);
        assert_eq!(config.smtp.from, "Learn IELTS <no-reply@learn-ielts.local>");
        assert!(config.nats_url.is_none());
        assert!(config.database_admin_url.is_none());
    }

    #[test]
    fn invalid_values_name_the_variable_but_never_show_it() {
        let secret = "definitely-not-base64!";
        let error = config(&[URL, (SECRET_KEY_VAR, secret)]).err().unwrap();
        assert_eq!(error, ConfigError::Invalid(SECRET_KEY_VAR));
        assert!(!format!("{error}").contains(secret));
        let short = STANDARD.encode([1u8; 16]);
        assert_eq!(
            config(&[URL, (SECRET_KEY_VAR, &short)]).err(),
            Some(ConfigError::Invalid(SECRET_KEY_VAR))
        );
        assert_eq!(
            config(&[URL, (INTERNAL_KEY_VAR, &short)]).err(),
            Some(ConfigError::Invalid(INTERNAL_KEY_VAR))
        );
        assert_eq!(
            config(&[URL, (SMTP_PORT_VAR, "99999")]).err(),
            Some(ConfigError::Invalid(SMTP_PORT_VAR))
        );
    }

    #[test]
    fn unset_keys_are_allowed_on_loopback_only() {
        let loopback: SocketAddr = "127.0.0.1:8081".parse().unwrap();
        let open: SocketAddr = "0.0.0.0:8081".parse().unwrap();
        let mut dev = config(&[URL]).unwrap();
        let resolved = resolve_keys(&mut dev, loopback, &SystemRandom).unwrap();
        assert!(resolved.identity_key_is_temporary);

        let mut exposed = config(&[URL]).unwrap();
        assert_eq!(
            resolve_keys(&mut exposed, open, &SystemRandom).err(),
            Some(ConfigError::RequiredOffLoopback(SECRET_KEY_VAR))
        );

        let secret = STANDARD.encode([5u8; 32]);
        let internal = STANDARD.encode([6u8; 32]);
        let mut only_secret = config(&[URL, (SECRET_KEY_VAR, &secret)]).unwrap();
        assert_eq!(
            resolve_keys(&mut only_secret, open, &SystemRandom).err(),
            Some(ConfigError::RequiredOffLoopback(INTERNAL_KEY_VAR))
        );
        let mut both = config(&[
            URL,
            (SECRET_KEY_VAR, &secret),
            (INTERNAL_KEY_VAR, &internal),
        ])
        .unwrap();
        let resolved = resolve_keys(&mut both, open, &SystemRandom).unwrap();
        assert!(!resolved.identity_key_is_temporary);
    }
}
