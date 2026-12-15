//! The correction a person makes to the answer of a question (F01-R08): what a request may
//! hold. Pure.

use std::collections::BTreeSet;

use common::problem::FieldError;
use serde_json::{Map, Value};

use super::tree::{MAX_NOTE_CHARS, MAX_VARIANT_CHARS, MAX_VARIANTS};

/// A checked request: the accepted answers trimmed, and the optional note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub accepted: Vec<String>,
    pub note: Option<String>,
}

/// Reads `{accepted: [...], note?}`. Every problem is listed, none stops the others.
pub fn parse(map: &Map<String, Value>) -> Result<Override, Vec<FieldError>> {
    let mut errors = Vec::new();
    let mut accepted = Vec::new();
    match map.get("accepted") {
        None => errors.push(FieldError::new("accepted", "REQUIRED")),
        Some(Value::Array(items)) => {
            if items.is_empty() {
                errors.push(FieldError::new("accepted", "REQUIRED"));
            } else if items.len() > MAX_VARIANTS {
                errors.push(FieldError::new("accepted", "TOO_MANY_VARIANTS"));
            }
            let mut seen = BTreeSet::new();
            for (index, item) in items.iter().take(MAX_VARIANTS).enumerate() {
                let field = format!("accepted[{index}]");
                let Some(text) = item.as_str().map(str::trim) else {
                    errors.push(FieldError::new(&field, "INVALID"));
                    continue;
                };
                if text.is_empty() || text.chars().count() > MAX_VARIANT_CHARS {
                    errors.push(FieldError::new(&field, "INVALID"));
                } else if !seen.insert(text.to_lowercase()) {
                    errors.push(FieldError::new(&field, "DUPLICATE"));
                } else {
                    accepted.push(text.to_owned());
                }
            }
        }
        Some(_) => errors.push(FieldError::new("accepted", "INVALID")),
    }
    let note = match map.get("note") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.chars().count() <= MAX_NOTE_CHARS => Some(text.clone()),
        Some(_) => {
            errors.push(FieldError::new("note", "INVALID"));
            None
        }
    };
    if errors.is_empty() {
        Ok(Override { accepted, note })
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(value: Value) -> Result<Override, Vec<(String, String)>> {
        let Value::Object(map) = value else {
            panic!("not an object")
        };
        parse(&map).map_err(|errors| {
            errors
                .into_iter()
                .map(|error| (error.field, error.code))
                .collect()
        })
    }

    fn fail(field: &str, code: &str) -> Result<Override, Vec<(String, String)>> {
        Err(vec![(field.to_owned(), code.to_owned())])
    }

    #[test]
    fn f01_r08_a_good_request_is_trimmed() {
        let found = read(json!({"accepted": ["  library ", "the library"], "note": "heard it"}));
        assert_eq!(
            found,
            Ok(Override {
                accepted: vec!["library".to_owned(), "the library".to_owned()],
                note: Some("heard it".to_owned()),
            })
        );
    }

    #[test]
    fn f01_r08_each_rule_has_its_code() {
        assert_eq!(read(json!({})), fail("accepted", "REQUIRED"));
        assert_eq!(read(json!({"accepted": []})), fail("accepted", "REQUIRED"));
        assert_eq!(read(json!({"accepted": "x"})), fail("accepted", "INVALID"));
        let many: Vec<String> = (0..21).map(|n| format!("a{n}")).collect();
        assert_eq!(
            read(json!({"accepted": many})),
            fail("accepted", "TOO_MANY_VARIANTS")
        );
        assert_eq!(
            read(json!({"accepted": ["x".repeat(201)]})),
            fail("accepted[0]", "INVALID")
        );
        assert!(read(json!({"accepted": ["x".repeat(200)]})).is_ok());
        assert_eq!(
            read(json!({"accepted": ["   "]})),
            fail("accepted[0]", "INVALID")
        );
        assert_eq!(
            read(json!({"accepted": ["Cat", " cat"]})),
            fail("accepted[1]", "DUPLICATE")
        );
        assert_eq!(
            read(json!({"accepted": ["a"], "note": "n".repeat(501)})),
            fail("note", "INVALID")
        );
        assert!(read(json!({"accepted": ["a"], "note": "n".repeat(500)})).is_ok());
    }
}
