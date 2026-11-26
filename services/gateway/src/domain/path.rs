//! Path hygiene: a path that a proxy in front of a service could read in another way is refused
//! before routing, so `/api/v1/x/..%2f..` never turns into `/internal` further down.

/// Percent-encodings (any case) of a dot, a slash, a backslash and a NUL byte.
const FORBIDDEN_ENCODINGS: [&str; 4] = ["%2e", "%2f", "%5c", "%00"];
const FORBIDDEN_SEQUENCES: [&str; 2] = ["..", "//"];
const FORBIDDEN_CHARS: [char; 2] = ['\\', '\0'];

pub fn is_clean(path: &str) -> bool {
    if !path.starts_with('/') {
        return false;
    }
    if path.contains(FORBIDDEN_CHARS) {
        return false;
    }
    if FORBIDDEN_SEQUENCES.iter().any(|bad| path.contains(bad)) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    !FORBIDDEN_ENCODINGS.iter().any(|bad| lower.contains(bad))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_paths_are_clean() {
        for path in [
            "/",
            "/health",
            "/api/v1/me",
            "/api/v1/attempts/0192f1a0/responses",
            "/api/v1/dictionary/a%20b",
        ] {
            assert!(is_clean(path), "{path}");
        }
    }

    #[test]
    fn tricks_are_refused() {
        for path in [
            "",
            "api/v1/me",
            "//internal/v1/jwks",
            "/api/v1/../internal/v1/jwks",
            "/api/v1/%2e%2e/internal",
            "/api/v1/%2E%2e/internal",
            "/api/v1/me%2f..%2f..%2finternal",
            "/api/v1/me%2Fx",
            "/api/v1/me\\..\\internal",
            "/api/v1/me%5Cx",
            "/api/v1/me%5cx",
            "/api/v1/me%00",
            "/api/v1/me\0",
            "/api/v1/a..b",
        ] {
            assert!(!is_clean(path), "{path:?}");
        }
    }
}
