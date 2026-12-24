//! Reading a request body: a size limit, strict JSON objects, and field-by-field validation.

use axum::body::{Body, Bytes};
use axum::http::{StatusCode, Uri};
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value};

use super::error::{ApiError, ApiResult};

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

pub const MAX_BODY_BYTES: usize = 64 * 1024;

pub async fn read_body(body: Body) -> ApiResult<Bytes> {
    axum::body::to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|_| {
            ApiError::from(Problem::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                code::PAYLOAD_TOO_LARGE,
                "The request body is too large.",
            ))
        })
}

/// The body when it is at most `max` bytes, for a route with its own limit.
pub async fn read_body_up_to(body: Body, max: usize) -> Option<Bytes> {
    axum::body::to_bytes(body, max).await.ok()
}

/// The `422` of one bad field or query parameter.
pub fn field_error(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

/// A path id. One that is not a UUID names nothing, so it is a plain 404.
pub fn parse_id(text: &str) -> ApiResult<uuid::Uuid> {
    uuid::Uuid::parse_str(text).map_err(|_| ApiError::not_found())
}

/// A JSON object whose keys are all in `allowed`. Anything else is a `422` that names each
/// unknown key, so a hostile body (`roles`, `account_type`) is refused, not ignored.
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

/// Collects field errors while a body is read, so the answer lists every bad field at once.
#[derive(Default)]
pub struct FieldReader {
    errors: Vec<FieldError>,
}

impl FieldReader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalid(&mut self, field: &str) {
        self.errors.push(FieldError::new(field, "INVALID"));
    }

    pub fn extend(&mut self, errors: Vec<FieldError>) {
        self.errors.extend(errors);
    }

    /// A required string.
    pub fn string<'a>(&mut self, map: &'a Map<String, Value>, field: &str) -> Option<&'a str> {
        match map.get(field) {
            None => {
                self.errors.push(FieldError::new(field, "REQUIRED"));
                None
            }
            Some(Value::String(text)) => Some(text),
            Some(_) => {
                self.invalid(field);
                None
            }
        }
    }

    /// A required string whose field errors carry `name` (a path inside a nested body).
    pub fn string_named<'a>(
        &mut self,
        map: &'a Map<String, Value>,
        field: &str,
        name: &str,
    ) -> Option<&'a str> {
        match map.get(field) {
            None => {
                self.errors.push(FieldError::new(name, "REQUIRED"));
                None
            }
            Some(Value::String(text)) => Some(text),
            Some(_) => {
                self.invalid(name);
                None
            }
        }
    }

    /// A required whole number.
    pub fn integer(&mut self, map: &Map<String, Value>, field: &str) -> Option<i64> {
        match map.get(field) {
            None => {
                self.errors.push(FieldError::new(field, "REQUIRED"));
                None
            }
            Some(value) => {
                let number = value.as_i64();
                if number.is_none() {
                    self.invalid(field);
                }
                number
            }
        }
    }

    /// A required list.
    pub fn array<'a>(
        &mut self,
        map: &'a Map<String, Value>,
        field: &str,
    ) -> Option<&'a Vec<Value>> {
        match map.get(field) {
            None => {
                self.errors.push(FieldError::new(field, "REQUIRED"));
                None
            }
            Some(Value::Array(items)) => Some(items),
            Some(_) => {
                self.invalid(field);
                None
            }
        }
    }

    pub fn object<'a>(
        &mut self,
        map: &'a Map<String, Value>,
        field: &str,
        allowed: &[&str],
    ) -> Option<&'a Map<String, Value>> {
        match map.get(field) {
            None => {
                self.errors.push(FieldError::new(field, "REQUIRED"));
                None
            }
            Some(Value::Object(inner)) => {
                for key in inner.keys().filter(|key| !allowed.contains(&key.as_str())) {
                    self.errors
                        .push(FieldError::new(&format!("{field}.{key}"), "UNKNOWN_FIELD"));
                }
                Some(inner)
            }
            Some(_) => {
                self.invalid(field);
                None
            }
        }
    }

    pub fn finish(self) -> ApiResult<()> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(ApiError::from(Problem::validation(self.errors)))
        }
    }
}

/// `?a=1&b=2` as pairs, percent-decoded. Unknown names are the caller's to ignore.
pub fn query_pairs(uri: &Uri) -> Vec<(String, String)> {
    uri.query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name), percent_decode(value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_keys_are_named() {
        let error = parse_object(
            br#"{"email":"a","roles":["admin"],"account_type":"staff"}"#,
            &["email"],
        )
        .unwrap_err();
        let fields: Vec<_> = error
            .0
            .errors
            .iter()
            .map(|e| (e.field.as_str(), e.code.as_str()))
            .collect();
        assert_eq!(
            fields,
            [
                ("account_type", "UNKNOWN_FIELD"),
                ("roles", "UNKNOWN_FIELD")
            ]
        );
        assert_eq!(error.0.status, 422);
    }

    #[test]
    fn broken_json_is_a_400_and_a_non_object_is_a_422() {
        assert_eq!(parse_object(b"{", &[]).unwrap_err().0.status, 400);
        assert_eq!(parse_object(b"", &[]).unwrap_err().0.status, 400);
        assert_eq!(parse_object(b"[1]", &[]).unwrap_err().0.status, 422);
        assert_eq!(parse_object(b"null", &[]).unwrap_err().0.status, 422);
    }

    #[test]
    fn reader_collects_every_problem() {
        let map = parse_object(br#"{"a":1,"nested":{"x":1}}"#, &["a", "b", "nested"]).unwrap();
        let mut reader = FieldReader::new();
        assert_eq!(reader.string(&map, "a"), None);
        assert_eq!(reader.string(&map, "b"), None);
        reader.object(&map, "nested", &["y"]);
        let error = reader.finish().unwrap_err();
        let fields: Vec<_> = error
            .0
            .errors
            .iter()
            .map(|e| (e.field.as_str(), e.code.as_str()))
            .collect();
        assert_eq!(
            fields,
            [
                ("a", "INVALID"),
                ("b", "REQUIRED"),
                ("nested.x", "UNKNOWN_FIELD")
            ]
        );
    }

    #[test]
    fn query_pairs_are_decoded() {
        let uri: Uri = "/x?limit=20&cursor=a%2Db_c&flag&q=a+b".parse().unwrap();
        assert_eq!(
            query_pairs(&uri),
            [
                ("limit".to_owned(), "20".to_owned()),
                ("cursor".to_owned(), "a-b_c".to_owned()),
                ("flag".to_owned(), String::new()),
                ("q".to_owned(), "a b".to_owned()),
            ]
        );
        let none: Uri = "/x".parse().unwrap();
        assert!(query_pairs(&none).is_empty());
    }
}
