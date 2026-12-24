//! Reading a request body: a size limit and strict JSON objects.

use axum::body::{Body, Bytes};
use axum::http::{StatusCode, Uri};
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value};

use super::error::{ApiError, ApiResult};

pub const SMALL_BODY_BYTES: usize = 16 * 1024;
pub const OPS_BODY_BYTES: usize = 512 * 1024;
pub const SYNC_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const ANNOTATIONS_BODY_BYTES: usize = 1536 * 1024;

pub async fn read_body(body: Body, limit: usize) -> ApiResult<Bytes> {
    axum::body::to_bytes(body, limit).await.map_err(|_| {
        ApiError::from(Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            code::PAYLOAD_TOO_LARGE,
            "The request body is too large.",
        ))
    })
}

/// `%2F` becomes `/`, `+` becomes a space. A bad escape stays as written.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], escaped) {
            (b'%', Some(byte)) => {
                out.push(byte);
                index += 2;
            }
            (b'+', _) => out.push(b' '),
            (other, _) => out.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The decoded pairs of a query string, in the order they were written.
pub fn query_pairs(uri: &Uri) -> Vec<(String, String)> {
    uri.query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

/// A path id. One that is not a UUID names nothing, so it is a plain 404.
pub fn parse_id(text: &str) -> ApiResult<uuid::Uuid> {
    uuid::Uuid::parse_str(text).map_err(|_| ApiError::not_found())
}

/// A JSON object whose keys are all in `allowed`. Anything else is a `422` that names each
/// unknown key, so a hostile body (`user_id`, `state`) is refused, not ignored.
pub fn parse_object(bytes: &[u8], allowed: &[&str]) -> ApiResult<Map<String, Value>> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ApiError::from(Problem::bad_request("The body is not valid JSON.")))?;
    let Value::Object(map) = value else {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            "body", "INVALID",
        )])));
    };
    let unknown: Vec<FieldError> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(|key| FieldError::new(key, "UNKNOWN_FIELD"))
        .collect();
    if unknown.is_empty() {
        Ok(map)
    } else {
        Err(ApiError::from(Problem::validation(unknown)))
    }
}

/// The `lease_token` of a body. A body with no token, or one that is not a string, is a `422`.
pub fn lease_token(map: &Map<String, Value>) -> ApiResult<&str> {
    match map.get("lease_token") {
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(field_error("lease_token", "INVALID")),
        None => Err(field_error("lease_token", "REQUIRED")),
    }
}

pub fn field_error(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_keys_are_named() {
        let error =
            parse_object(br#"{"user_id":"a","state":"graded"}"#, &["device_name"]).unwrap_err();
        let fields: Vec<_> = error
            .0
            .errors
            .iter()
            .map(|e| (e.field.as_str(), e.code.as_str()))
            .collect();
        assert_eq!(
            fields,
            [("state", "UNKNOWN_FIELD"), ("user_id", "UNKNOWN_FIELD")]
        );
        assert_eq!(error.0.status, 422);
    }

    #[test]
    fn broken_json_is_a_400_and_a_non_object_is_a_422() {
        assert_eq!(parse_object(b"{", &[]).unwrap_err().0.status, 400);
        assert_eq!(parse_object(b"[1]", &[]).unwrap_err().0.status, 422);
    }
}
