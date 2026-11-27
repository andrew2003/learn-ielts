//! The checks on the list of highlights, notes and marks.

use std::collections::BTreeSet;

use serde_json::Value;
use uuid::Uuid;

use common::problem::FieldError;

pub const MAX_ITEMS: usize = 500;
pub const MAX_TEXT: usize = 2000;

/// Reads `items`. Each question must be one of `questions`, ids must be unique, a highlight
/// needs `start <= end`.
pub fn parse_items(
    value: Option<&Value>,
    questions: &BTreeSet<Uuid>,
) -> Result<Vec<Value>, Vec<FieldError>> {
    let Some(Value::Array(items)) = value else {
        let code = if value.is_some() {
            "INVALID"
        } else {
            "REQUIRED"
        };
        return Err(vec![FieldError::new("items", code)]);
    };
    if items.len() > MAX_ITEMS {
        return Err(vec![FieldError::new("items", "TOO_MANY")]);
    }
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    let mut clean = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match parse_item(index, item, questions, &mut seen) {
            Ok(value) => clean.push(value),
            Err(found) => errors.extend(found),
        }
    }
    if errors.is_empty() {
        Ok(clean)
    } else {
        Err(errors)
    }
}

fn parse_item(
    index: usize,
    item: &Value,
    questions: &BTreeSet<Uuid>,
    seen: &mut BTreeSet<Uuid>,
) -> Result<Value, Vec<FieldError>> {
    let place = format!("items[{index}]");
    let field = |name: &str| format!("{place}.{name}");
    let Value::Object(map) = item else {
        return Err(vec![FieldError::new(&place, "INVALID")]);
    };
    let mut errors: Vec<FieldError> = map
        .keys()
        .filter(|key| {
            !["id", "kind", "question_id", "start", "end", "text"].contains(&key.as_str())
        })
        .map(|key| FieldError::new(&field(key), "UNKNOWN_FIELD"))
        .collect();
    let id = map
        .get("id")
        .and_then(Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok());
    match id {
        None => errors.push(FieldError::new(&field("id"), "INVALID")),
        Some(id) => {
            if !seen.insert(id) {
                errors.push(FieldError::new(&field("id"), "DUPLICATE"));
            }
        }
    }
    let kind = map.get("kind").and_then(Value::as_str);
    if !matches!(kind, Some("highlight" | "note" | "mark")) {
        errors.push(FieldError::new(&field("kind"), "INVALID"));
    }
    let question = map
        .get("question_id")
        .and_then(Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok());
    match question {
        None => errors.push(FieldError::new(&field("question_id"), "INVALID")),
        Some(question) if !questions.contains(&question) => {
            errors.push(FieldError::new(&field("question_id"), "UNKNOWN_QUESTION"));
        }
        Some(_) => {}
    }
    let number = |name: &str, errors: &mut Vec<FieldError>| match map.get(name) {
        None => None,
        Some(found) => {
            let parsed = found.as_u64();
            if parsed.is_none() {
                errors.push(FieldError::new(&field(name), "INVALID"));
            }
            parsed
        }
    };
    let start = number("start", &mut errors);
    let end = number("end", &mut errors);
    if kind == Some("highlight") {
        match (start, end) {
            (Some(start), Some(end)) if start <= end => {}
            (Some(_), Some(_)) => errors.push(FieldError::new(&field("start"), "AFTER_END")),
            _ => errors.push(FieldError::new(&field("start"), "REQUIRED")),
        }
    }
    match map.get("text") {
        None => {}
        Some(Value::String(text)) if text.chars().count() <= MAX_TEXT => {}
        Some(_) => errors.push(FieldError::new(&field("text"), "INVALID")),
    }
    if errors.is_empty() {
        Ok(item.clone())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(question: Uuid, extra: Value) -> Value {
        let mut base = json!({
            "id": Uuid::now_v7(),
            "kind": "highlight",
            "question_id": question,
            "start": 1,
            "end": 5,
        });
        if let (Some(map), Value::Object(more)) = (base.as_object_mut(), extra) {
            map.extend(more);
        }
        base
    }

    #[test]
    fn f02_r05_items_are_checked() {
        let question = Uuid::now_v7();
        let known: BTreeSet<Uuid> = [question].into();
        let good = json!([item(question, json!({}))]);
        assert_eq!(parse_items(Some(&good), &known).unwrap().len(), 1);
        let unknown = json!([item(Uuid::now_v7(), json!({}))]);
        assert_eq!(
            parse_items(Some(&unknown), &known).unwrap_err()[0].field,
            "items[0].question_id"
        );
        let backwards = json!([item(question, json!({"start": 9, "end": 2}))]);
        assert_eq!(
            parse_items(Some(&backwards), &known).unwrap_err()[0].code,
            "AFTER_END"
        );
        let first = item(question, json!({}));
        let twin = json!([first.clone(), first]);
        assert_eq!(
            parse_items(Some(&twin), &known).unwrap_err()[0].code,
            "DUPLICATE"
        );
        let long = json!([item(
            question,
            json!({"kind": "note", "text": "x".repeat(2001)})
        )]);
        assert!(parse_items(Some(&long), &known).is_err());
        let many: Vec<Value> = (0..501).map(|_| item(question, json!({}))).collect();
        assert!(parse_items(Some(&Value::Array(many)), &known).is_err());
        assert!(parse_items(Some(&json!([])), &known).unwrap().is_empty());
    }
}
