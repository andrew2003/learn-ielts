//! The checks on answer operations, and the merge rule between two operations on one question.

use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use common::problem::FieldError;

use super::rules::FUTURE_TOLERANCE_MS;

pub const MAX_STRING: usize = 200;
pub const MAX_LIST: usize = 10;
pub const MAX_LIST_STRING: usize = 100;
pub const MAX_OPS_SAVE: usize = 100;
pub const MAX_OPS_SYNC: usize = 200;
pub const MAX_SYNC_ITEMS: usize = 20;

/// One answer operation as the client sent it, already checked for shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub op_id: Uuid,
    pub seq: i32,
    pub question_id: Uuid,
    /// A string, a list of strings, or JSON null.
    pub value: Value,
    pub client_ts: OffsetDateTime,
}

/// Why an operation was not applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Stale,
    SeqConflict,
    FutureTimestamp,
    UnknownQuestion,
    InvalidValue,
    /// The question was revealed (practice): its answer is frozen.
    Revealed,
}

impl Reject {
    pub fn code(self) -> &'static str {
        match self {
            Reject::Stale => "STALE",
            Reject::SeqConflict => "SEQ_CONFLICT",
            Reject::FutureTimestamp => "FUTURE_TIMESTAMP",
            Reject::UnknownQuestion => "UNKNOWN_QUESTION",
            Reject::InvalidValue => "INVALID_VALUE",
            Reject::Revealed => "REVEALED",
        }
    }

    pub fn parse(code: &str) -> Option<Reject> {
        [
            Reject::Stale,
            Reject::SeqConflict,
            Reject::FutureTimestamp,
            Reject::UnknownQuestion,
            Reject::InvalidValue,
            Reject::Revealed,
        ]
        .into_iter()
        .find(|reject| reject.code() == code)
    }

    /// The reasons that carry the answer that won.
    pub fn has_current(self) -> bool {
        matches!(self, Reject::Stale | Reject::SeqConflict | Reject::Revealed)
    }
}

/// What to do with an operation whose question already has an answer with `current_seq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    Apply,
    Reject(Reject),
}

/// For one question the highest `seq` wins whatever the arrival order. The same `seq` from
/// another operation: the one received first stays.
pub fn merge(current_seq: Option<i32>, incoming_seq: i32) -> Merge {
    match current_seq {
        None => Merge::Apply,
        Some(current) if incoming_seq > current => Merge::Apply,
        Some(current) if incoming_seq == current => Merge::Reject(Reject::SeqConflict),
        Some(_) => Merge::Reject(Reject::Stale),
    }
}

pub fn is_future(client_ts: OffsetDateTime, now: OffsetDateTime) -> bool {
    (client_ts - now).whole_milliseconds() > i128::from(FUTURE_TOLERANCE_MS)
}

/// Does the value have the shape this kind of question takes? Choose-many questions take a
/// list; every other kind takes a string. A cleared answer (null) fits both.
pub fn fits_question(value: &Value, question_type: &str) -> bool {
    match value {
        Value::Null => true,
        Value::Array(_) => question_type == "multiple_choice_many",
        Value::String(_) => question_type != "multiple_choice_many",
        _ => false,
    }
}

fn valid_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.chars().count() <= MAX_STRING,
        Value::Array(items) => {
            items.len() <= MAX_LIST
                && items.iter().all(|item| {
                    item.as_str()
                        .is_some_and(|text| text.chars().count() <= MAX_LIST_STRING)
                })
        }
        _ => false,
    }
}

/// Reads `ops` of a request body. Each problem names its place: `ops[3].value`.
pub fn parse_ops(
    prefix: &str,
    value: Option<&Value>,
    max: usize,
) -> Result<Vec<Op>, Vec<FieldError>> {
    let Some(Value::Array(items)) = value else {
        let code = if value.is_some() {
            "INVALID"
        } else {
            "REQUIRED"
        };
        return Err(vec![FieldError::new(prefix, code)]);
    };
    if items.is_empty() || items.len() > max {
        return Err(vec![FieldError::new(prefix, "INVALID")]);
    }
    let mut ops = Vec::with_capacity(items.len());
    let mut errors = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let place = format!("{prefix}[{index}]");
        match parse_op(&place, item) {
            Ok(op) => ops.push(op),
            Err(found) => errors.extend(found),
        }
    }
    if errors.is_empty() {
        Ok(ops)
    } else {
        Err(errors)
    }
}

fn parse_op(place: &str, item: &Value) -> Result<Op, Vec<FieldError>> {
    let Value::Object(map) = item else {
        return Err(vec![FieldError::new(place, "INVALID")]);
    };
    let mut errors: Vec<FieldError> = map
        .keys()
        .filter(|key| {
            !["op_id", "seq", "question_id", "value", "client_ts"].contains(&key.as_str())
        })
        .map(|key| FieldError::new(&format!("{place}.{key}"), "UNKNOWN_FIELD"))
        .collect();
    let field = |name: &str| format!("{place}.{name}");
    let uuid_of = |name: &str, errors: &mut Vec<FieldError>| match map.get(name) {
        None => {
            errors.push(FieldError::new(&field(name), "REQUIRED"));
            None
        }
        Some(found) => {
            let parsed = found.as_str().and_then(|text| Uuid::parse_str(text).ok());
            if parsed.is_none() {
                errors.push(FieldError::new(&field(name), "INVALID"));
            }
            parsed
        }
    };
    let op_id = uuid_of("op_id", &mut errors);
    let question_id = uuid_of("question_id", &mut errors);
    let seq = match map.get("seq") {
        None => {
            errors.push(FieldError::new(&field("seq"), "REQUIRED"));
            None
        }
        Some(found) => {
            let parsed = found
                .as_i64()
                .filter(|number| *number >= 1)
                .and_then(|number| i32::try_from(number).ok());
            if parsed.is_none() {
                errors.push(FieldError::new(&field("seq"), "INVALID"));
            }
            parsed
        }
    };
    let client_ts = match map.get("client_ts") {
        None => {
            errors.push(FieldError::new(&field("client_ts"), "REQUIRED"));
            None
        }
        Some(found) => {
            let parsed = found
                .as_str()
                .and_then(|text| OffsetDateTime::parse(text, &Rfc3339).ok());
            if parsed.is_none() {
                errors.push(FieldError::new(&field("client_ts"), "INVALID"));
            }
            parsed
        }
    };
    let value = match map.get("value") {
        None => {
            errors.push(FieldError::new(&field("value"), "REQUIRED"));
            None
        }
        Some(found) if valid_value(found) => Some(found.clone()),
        Some(_) => {
            errors.push(FieldError::new(&field("value"), "INVALID"));
            None
        }
    };
    match (op_id, seq, question_id, value, client_ts) {
        (Some(op_id), Some(seq), Some(question_id), Some(value), Some(client_ts))
            if errors.is_empty() =>
        {
            Ok(Op {
                op_id,
                seq,
                question_id,
                value,
                client_ts,
            })
        }
        _ => Err(errors),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_highest_seq_wins_and_a_tie_keeps_the_first() {
        assert_eq!(merge(None, 1), Merge::Apply);
        assert_eq!(merge(Some(3), 5), Merge::Apply);
        assert_eq!(merge(Some(5), 3), Merge::Reject(Reject::Stale));
        assert_eq!(merge(Some(5), 5), Merge::Reject(Reject::SeqConflict));
    }

    #[test]
    fn a_clock_five_minutes_ahead_is_still_believed() {
        let now = OffsetDateTime::now_utc();
        assert!(!is_future(now + time::Duration::milliseconds(300_000), now));
        assert!(is_future(now + time::Duration::milliseconds(300_001), now));
        assert!(!is_future(now - time::Duration::hours(2), now));
    }

    #[test]
    fn values_fit_the_question_kind() {
        assert!(fits_question(&json!("library"), "note_completion"));
        assert!(fits_question(&Value::Null, "multiple_choice_many"));
        assert!(fits_question(&json!(["A", "C"]), "multiple_choice_many"));
        assert!(!fits_question(&json!(["A"]), "note_completion"));
        assert!(!fits_question(&json!("A"), "multiple_choice_many"));
    }

    fn op(extra: Value) -> Value {
        let mut base = json!({
            "op_id": Uuid::now_v7(),
            "seq": 1,
            "question_id": Uuid::now_v7(),
            "value": "x",
            "client_ts": "2026-11-24T02:07:11Z",
        });
        if let (Some(map), Value::Object(more)) = (base.as_object_mut(), extra) {
            map.extend(more);
        }
        base
    }

    #[test]
    fn f13_r01_bad_values_are_named_by_place() {
        let long = "x".repeat(201);
        for (bad, field) in [
            (json!({"value": long}), "ops[0].value"),
            (json!({"value": vec!["a"; 11]}), "ops[0].value"),
            (json!({"value": {"a": 1}}), "ops[0].value"),
            (json!({"value": 5}), "ops[0].value"),
            (json!({"seq": 0}), "ops[0].seq"),
            (json!({"op_id": "nope"}), "ops[0].op_id"),
            (json!({"client_ts": "yesterday"}), "ops[0].client_ts"),
            (json!({"extra": 1}), "ops[0].extra"),
        ] {
            let errors = parse_ops("ops", Some(&json!([op(bad)])), 100).unwrap_err();
            assert_eq!(errors[0].field, field);
        }
        assert!(parse_ops("ops", Some(&json!([])), 100).is_err());
        assert!(parse_ops("ops", None, 100).is_err());
        let many = vec![op(json!({})); 101];
        assert!(parse_ops("ops", Some(&Value::Array(many)), 100).is_err());
        let ok = parse_ops(
            "ops",
            Some(&json!([
                op(json!({"value": null})),
                op(json!({"value": ["a", "b"]}))
            ])),
            100,
        )
        .unwrap();
        assert_eq!(ok.len(), 2);
    }
}
