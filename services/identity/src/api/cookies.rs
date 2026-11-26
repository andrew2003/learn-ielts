//! The two session cookies. Both are `HttpOnly; Secure; SameSite=Lax`.

use axum::http::{HeaderMap, HeaderValue, header};
use common::auth::ACCESS_TOKEN_TTL_SECS;

use crate::domain::session::REFRESH_COOKIE_MAX_AGE_SECS;

pub const ACCESS_COOKIE: &str = "ielts_at";
pub const REFRESH_COOKIE: &str = "ielts_rt";
const ACCESS_PATH: &str = "/";
const REFRESH_PATH: &str = "/api/v1/auth";

fn cookie(name: &str, value: &str, path: &str, max_age: i64) -> String {
    format!("{name}={value}; Path={path}; Max-Age={max_age}; HttpOnly; Secure; SameSite=Lax")
}

pub fn access(value: &str) -> String {
    cookie(ACCESS_COOKIE, value, ACCESS_PATH, ACCESS_TOKEN_TTL_SECS)
}

pub fn refresh(value: &str) -> String {
    cookie(
        REFRESH_COOKIE,
        value,
        REFRESH_PATH,
        REFRESH_COOKIE_MAX_AGE_SECS,
    )
}

pub fn clear_access() -> String {
    cookie(ACCESS_COOKIE, "", ACCESS_PATH, 0)
}

pub fn clear_refresh() -> String {
    cookie(REFRESH_COOKIE, "", REFRESH_PATH, 0)
}

pub fn append(headers: &mut HeaderMap, set_cookie: &str) {
    if let Ok(value) = HeaderValue::from_str(set_cookie) {
        headers.append(header::SET_COOKIE, value);
    }
}

/// Value of the cookie called `name`, if the request has exactly one non-empty one.
pub fn read(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut found = None;
    for value in headers.get_all(header::COOKIE) {
        let Ok(text) = value.to_str() else { continue };
        for pair in text.split(';') {
            let Some((key, value)) = pair.trim().split_once('=') else {
                continue;
            };
            if key == name && !value.is_empty() {
                if found.is_some() {
                    return None;
                }
                found = Some(value.to_owned());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_15_cookie_attributes() {
        assert_eq!(
            access("tok"),
            "ielts_at=tok; Path=/; Max-Age=600; HttpOnly; Secure; SameSite=Lax"
        );
        assert_eq!(
            refresh("tok"),
            "ielts_rt=tok; Path=/api/v1/auth; Max-Age=2592000; HttpOnly; Secure; SameSite=Lax"
        );
        assert!(clear_access().contains("Max-Age=0"));
        assert!(clear_refresh().contains("Path=/api/v1/auth; Max-Age=0"));
    }

    #[test]
    fn reads_one_cookie_among_others() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; ielts_rt=abc_-; b=2"),
        );
        assert_eq!(read(&headers, "ielts_rt").as_deref(), Some("abc_-"));
        assert_eq!(read(&headers, "ielts_at"), None);
    }

    #[test]
    fn a_repeated_or_empty_cookie_is_not_read() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_static("ielts_rt=a"));
        headers.append(header::COOKIE, HeaderValue::from_static("ielts_rt=b"));
        assert_eq!(read(&headers, "ielts_rt"), None);
        let mut empty = HeaderMap::new();
        empty.insert(header::COOKIE, HeaderValue::from_static("ielts_rt="));
        assert_eq!(read(&empty, "ielts_rt"), None);
    }
}
