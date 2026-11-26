//! App versions (`X-App-Version`, `MIN_APP_VERSION`) and the paths an old app may still use so
//! that its saved work reaches the server.

use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a version")]
pub struct VersionError;

impl Version {
    pub const ZERO: Self = Self {
        major: 0,
        minor: 0,
        patch: 0,
    };

    /// `major.minor.patch`, numbers only; a `-pre` or `+build` tail is ignored. The numbers are
    /// compared as numbers, so `0.10.0` is newer than `0.9.0`.
    pub fn parse(text: &str) -> Result<Self, VersionError> {
        let core = text.trim().split(['-', '+']).next().ok_or(VersionError)?;
        let mut parts = core.split('.');
        let mut next = || -> Result<u32, VersionError> {
            let part = parts.next().ok_or(VersionError)?;
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(VersionError);
            }
            part.parse().map_err(|_| VersionError)
        };
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        if parts.next().is_some() {
            return Err(VersionError);
        }
        Ok(version)
    }

    pub fn is_older_than(self, other: Self) -> bool {
        self.cmp(&other) == Ordering::Less
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Sub-paths of `/attempts/{id}/` that an old app may call: they save or finish work in progress.
const ATTEMPT_RESCUE_ACTIONS: [&str; 7] = [
    "responses",
    "annotations",
    "events",
    "heartbeat",
    "leave",
    "claim",
    "submit",
];

/// `path` is the part after `/api/v1/`. True for the calls that must keep working for an app
/// older than the minimum: reading the minimum itself, refreshing the session, syncing, and
/// saving or ending an attempt. Starting a new attempt is not one of them.
pub fn is_rescue_path(method: &str, path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        ["meta"] => method == "GET",
        ["auth", "refresh"] => method == "POST",
        ["sync", ..] => true,
        ["attempts", _] => method == "GET",
        ["attempts", _, action] => ATTEMPT_RESCUE_ACTIONS.contains(action),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        let low = Version::parse("0.9.0").unwrap();
        let high = Version::parse("0.10.0").unwrap();
        assert!(low.is_older_than(high));
        assert!(!high.is_older_than(low));
        assert!(!high.is_older_than(high));
        assert_eq!(Version::parse("1.2.3-beta.1").unwrap().to_string(), "1.2.3");
    }

    #[test]
    fn garbage_is_not_a_version() {
        for text in [
            "", "abc", "1", "1.2", "1.2.3.4", "1..3", "a.b.c", "-1.0.0", "1.2.x",
        ] {
            assert!(Version::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn rescue_paths_are_the_documented_ones() {
        let yes = [
            ("GET", "meta"),
            ("POST", "auth/refresh"),
            ("POST", "sync/attempts"),
            ("GET", "sync/anything/deeper"),
            ("GET", "attempts/x"),
            ("POST", "attempts/x/claim"),
            ("POST", "attempts/x/heartbeat"),
            ("POST", "attempts/x/submit"),
            ("POST", "attempts/x/leave"),
            ("PUT", "attempts/x/responses"),
            ("PUT", "attempts/x/annotations"),
            ("POST", "attempts/x/events"),
        ];
        for (method, path) in yes {
            assert!(is_rescue_path(method, path), "{method} {path}");
        }
        let no = [
            ("POST", "attempts"),
            ("GET", "me"),
            ("POST", "attempts/x/answers"),
            ("DELETE", "attempts/x"),
            ("POST", "meta"),
            ("POST", "auth/otp"),
            ("GET", "attempts/x/diagnoses"),
        ];
        for (method, path) in no {
            assert!(!is_rescue_path(method, path), "{method} {path}");
        }
    }
}
