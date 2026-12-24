//! Reading and cleaning headers.

use axum::http::header::{AUTHORIZATION, CONNECTION, COOKIE};
use axum::http::{HeaderMap, HeaderName};

pub const ACCESS_COOKIE: &str = "ielts_at";
pub const REFRESH_COOKIE: &str = "ielts_rt";
pub const APP_VERSION_HEADER: &str = "x-app-version";
pub const REQUESTED_WITH_HEADER: &str = "x-requested-with";
pub const REQUESTED_WITH_VALUE: &str = "ielts-web";
pub const STEP_UP_HEADER: &str = "x-step-up";

const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

pub fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

pub fn has_app_cookie(headers: &HeaderMap) -> bool {
    cookie_value(headers, ACCESS_COOKIE).is_some()
        || cookie_value(headers, REFRESH_COOKIE).is_some()
}

/// The value after `Bearer `, if the header has that form.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = text(headers, AUTHORIZATION.as_str())?;
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty()).then(|| token.trim())
}

/// Bearer first (a native app), the access cookie otherwise (the web app).
pub fn access_token(headers: &HeaderMap) -> Option<&str> {
    bearer(headers).or_else(|| cookie_value(headers, ACCESS_COOKIE).filter(|v| !v.is_empty()))
}

fn is_identity_claim(name: &HeaderName) -> bool {
    let name = name.as_str();
    name.starts_with("x-user-") || name.starts_with("x-internal-") || name == "x-trace-id"
}

/// Removes what a client must never be able to say about itself.
pub fn strip_identity_claims(headers: &mut HeaderMap) {
    let names: Vec<HeaderName> = headers
        .keys()
        .filter(|name| is_identity_claim(name))
        .cloned()
        .collect();
    for name in names {
        headers.remove(name);
    }
}

fn named_in_connection(headers: &HeaderMap) -> Vec<HeaderName> {
    headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect()
}

/// Removes the headers that belong to one connection, not to the message.
pub fn strip_hop_by_hop(headers: &mut HeaderMap) {
    let named = named_in_connection(headers);
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
    for name in named {
        headers.remove(name);
    }
}

/// `X-Internal-*` is for services only; it never leaves the gateway in a response.
pub fn strip_internal_response_headers(headers: &mut HeaderMap) {
    let names: Vec<HeaderName> = headers
        .keys()
        .filter(|name| name.as_str().starts_with("x-internal-"))
        .cloned()
        .collect();
    for name in names {
        headers.remove(name);
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn map(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn cookie_is_found_among_others_and_across_lines() {
        let headers = map(&[
            ("cookie", "a=1; ielts_at=tok; b=2"),
            ("cookie", "ielts_rt=ref"),
        ]);
        assert_eq!(cookie_value(&headers, ACCESS_COOKIE), Some("tok"));
        assert_eq!(cookie_value(&headers, REFRESH_COOKIE), Some("ref"));
        assert_eq!(cookie_value(&headers, "missing"), None);
        assert!(has_app_cookie(&headers));
        assert!(!has_app_cookie(&map(&[("cookie", "a=1")])));
    }

    #[test]
    fn bearer_wins_over_the_cookie() {
        let headers = map(&[
            ("authorization", "Bearer abc"),
            ("cookie", "ielts_at=cookie"),
        ]);
        assert_eq!(access_token(&headers), Some("abc"));
        let headers = map(&[("cookie", "ielts_at=cookie")]);
        assert_eq!(access_token(&headers), Some("cookie"));
        for value in ["Basic abc", "Bearer", "Bearer  "] {
            assert_eq!(bearer(&map(&[("authorization", value)])), None, "{value}");
        }
    }

    #[test]
    fn identity_claims_are_removed_whatever_the_case() {
        let mut headers = map(&[
            ("X-User-Id", "u"),
            ("x-user-roles", "admin"),
            ("X-Internal-Auth", "forged"),
            ("X-Trace-Id", "hostile"),
            ("x-app-version", "0.1.0"),
            ("cookie", "ielts_at=x"),
        ]);
        strip_identity_claims(&mut headers);
        let left: Vec<&str> = headers.keys().map(HeaderName::as_str).collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(headers.contains_key("x-app-version") && headers.contains_key("cookie"));
    }

    #[test]
    fn hop_by_hop_headers_and_those_named_in_connection_go() {
        let mut headers = map(&[
            ("connection", "close, x-secret-hop"),
            ("x-secret-hop", "1"),
            ("transfer-encoding", "chunked"),
            ("upgrade", "websocket"),
            ("accept", "*/*"),
        ]);
        strip_hop_by_hop(&mut headers);
        let left: Vec<&str> = headers.keys().map(HeaderName::as_str).collect();
        assert_eq!(left, ["accept"]);
    }
}
