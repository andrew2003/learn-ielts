//! Settings that database and broker tests read from the environment.
//! A missing value is an error that says how to get one; a test never skips quietly.

use std::fmt;

pub const TEST_DATABASE_URL_VAR: &str = "TEST_DATABASE_URL";
pub const NATS_URL_VAR: &str = "NATS_URL";

/// A required variable is missing or empty. `Debug` prints the same hint as `Display`, because
/// a test that calls `unwrap` shows the `Debug` form.
#[derive(Clone, PartialEq, Eq)]
pub struct MissingEnv {
    pub name: &'static str,
}

impl fmt::Debug for MissingEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for MissingEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{name} is not set. Start a local stack with `python3 infra/local/slot.py up <slot>` \
             and export the values printed by `python3 infra/local/slot.py env <slot>`.",
            name = self.name
        )
    }
}

impl std::error::Error for MissingEnv {}

/// Pure part of the lookup, so a test can check it without changing the process environment.
pub fn require(name: &'static str, value: Option<&str>) -> Result<String, MissingEnv> {
    match value {
        Some(text) if !text.trim().is_empty() => Ok(text.to_owned()),
        _ => Err(MissingEnv { name }),
    }
}

pub fn require_env(name: &'static str) -> Result<String, MissingEnv> {
    require(name, std::env::var(name).ok().as_deref())
}

pub fn test_database_url() -> Result<String, MissingEnv> {
    require_env(TEST_DATABASE_URL_VAR)
}

pub fn nats_url() -> Result<String, MissingEnv> {
    require_env(NATS_URL_VAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_08_missing_test_database_url_fails_loudly() {
        let error = require(TEST_DATABASE_URL_VAR, None).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("slot.py up"), "{message}");
        assert!(message.contains(TEST_DATABASE_URL_VAR), "{message}");
    }

    #[test]
    fn t1_08_missing_env_debug_tells_how_to_start_a_slot() {
        let error = require(TEST_DATABASE_URL_VAR, None).unwrap_err();
        let debug = format!("{error:?}");
        assert!(debug.contains("slot.py up"), "{debug}");
        assert!(debug.contains(TEST_DATABASE_URL_VAR), "{debug}");
    }

    #[test]
    fn empty_value_counts_as_missing() {
        assert!(require(NATS_URL_VAR, Some("  ")).is_err());
        assert_eq!(
            require(NATS_URL_VAR, Some("nats://127.0.0.1:1")).as_deref(),
            Ok("nats://127.0.0.1:1")
        );
    }
}
