//! A small checker for the JSON a model returns. It keeps only the fields of the shape and
//! reports each problem as a path and a code, never as the offending text.

use serde_json::{Map, Value};

const MAX_ISSUES: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueCode {
    NotJson,
    Missing,
    WrongType,
    OutOfRange,
    NotInList,
    TooLong,
    TooMany,
}

impl IssueCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotJson => "NOT_JSON",
            Self::Missing => "MISSING",
            Self::WrongType => "WRONG_TYPE",
            Self::OutOfRange => "OUT_OF_RANGE",
            Self::NotInList => "NOT_IN_LIST",
            Self::TooLong => "TOO_LONG",
            Self::TooMany => "TOO_MANY",
        }
    }
}

/// One problem: where (`groups[1].questions[3]`, empty for the whole value) and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeIssue {
    pub path: String,
    pub code: IssueCode,
}

impl ShapeIssue {
    fn new(path: &str, code: IssueCode) -> Self {
        Self {
            path: path.to_owned(),
            code,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub shape: Shape,
    pub required: bool,
}

impl Field {
    pub fn required(name: &'static str, shape: Shape) -> Self {
        Self {
            name,
            shape,
            required: true,
        }
    }

    pub fn optional(name: &'static str, shape: Shape) -> Self {
        Self {
            name,
            shape,
            required: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Object(Vec<Field>),
    Array {
        item: Box<Shape>,
        max_items: usize,
    },
    Str {
        max_len: usize,
    },
    Int {
        min: i64,
        max: i64,
    },
    Number,
    Bool,
    Enum(Vec<&'static str>),
    Nullable(Box<Shape>),
    /// Kept as it is, for a part that the caller checks value by value.
    Any,
}

fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
}

impl Shape {
    pub fn array(item: Shape, max_items: usize) -> Self {
        Self::Array {
            item: Box::new(item),
            max_items,
        }
    }

    pub fn nullable(inner: Shape) -> Self {
        Self::Nullable(Box::new(inner))
    }

    /// The value as the shape wants it (extra fields dropped), or every problem found.
    pub fn check(&self, value: &Value) -> Result<Value, Vec<ShapeIssue>> {
        let mut issues = Vec::new();
        let cleaned = self.walk(value, "", &mut issues);
        match cleaned {
            Some(cleaned) if issues.is_empty() => Ok(cleaned),
            _ => Err(issues),
        }
    }

    fn walk(&self, value: &Value, path: &str, issues: &mut Vec<ShapeIssue>) -> Option<Value> {
        if issues.len() >= MAX_ISSUES {
            return None;
        }
        match self {
            Self::Nullable(inner) => {
                if value.is_null() {
                    Some(Value::Null)
                } else {
                    inner.walk(value, path, issues)
                }
            }
            Self::Any => Some(value.clone()),
            Self::Bool => value.as_bool().map(Value::Bool).or_else(|| {
                issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                None
            }),
            Self::Number => match value {
                Value::Number(_) => Some(value.clone()),
                _ => {
                    issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                    None
                }
            },
            Self::Int { min, max } => match value {
                Value::Number(number) => match number.as_i64() {
                    Some(n) if (*min..=*max).contains(&n) => Some(value.clone()),
                    Some(_) => {
                        issues.push(ShapeIssue::new(path, IssueCode::OutOfRange));
                        None
                    }
                    None => {
                        let code = if number.as_u64().is_some() {
                            IssueCode::OutOfRange
                        } else {
                            IssueCode::WrongType
                        };
                        issues.push(ShapeIssue::new(path, code));
                        None
                    }
                },
                _ => {
                    issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                    None
                }
            },
            Self::Str { max_len } => match value {
                Value::String(text) if text.chars().count() <= *max_len => Some(value.clone()),
                Value::String(_) => {
                    issues.push(ShapeIssue::new(path, IssueCode::TooLong));
                    None
                }
                _ => {
                    issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                    None
                }
            },
            Self::Enum(allowed) => match value {
                Value::String(text) if allowed.contains(&text.as_str()) => Some(value.clone()),
                Value::String(_) => {
                    issues.push(ShapeIssue::new(path, IssueCode::NotInList));
                    None
                }
                _ => {
                    issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                    None
                }
            },
            Self::Array { item, max_items } => {
                let Value::Array(items) = value else {
                    issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                    return None;
                };
                if items.len() > *max_items {
                    issues.push(ShapeIssue::new(path, IssueCode::TooMany));
                    return None;
                }
                let mut kept = Vec::with_capacity(items.len());
                for (index, element) in items.iter().enumerate() {
                    let element_path = format!("{path}[{index}]");
                    if let Some(cleaned) = item.walk(element, &element_path, issues) {
                        kept.push(cleaned);
                    }
                }
                Some(Value::Array(kept))
            }
            Self::Object(fields) => {
                let Value::Object(map) = value else {
                    issues.push(ShapeIssue::new(path, IssueCode::WrongType));
                    return None;
                };
                let mut kept = Map::new();
                for field in fields {
                    let field_path = join(path, field.name);
                    match map.get(field.name) {
                        None if field.required => {
                            issues.push(ShapeIssue::new(&field_path, IssueCode::Missing));
                        }
                        None => {}
                        Some(inner) => {
                            if let Some(cleaned) = field.shape.walk(inner, &field_path, issues) {
                                kept.insert(field.name.to_owned(), cleaned);
                            }
                        }
                    }
                }
                Some(Value::Object(kept))
            }
        }
    }

    /// The smallest value that passes the check.
    pub fn example(&self) -> Value {
        match self {
            Self::Object(fields) => Value::Object(
                fields
                    .iter()
                    .filter(|field| field.required)
                    .map(|field| (field.name.to_owned(), field.shape.example()))
                    .collect(),
            ),
            Self::Array { .. } => Value::Array(Vec::new()),
            Self::Str { .. } => Value::String(String::new()),
            Self::Int { min, .. } => Value::from(*min),
            Self::Number => Value::from(0),
            Self::Bool => Value::Bool(false),
            Self::Enum(allowed) => allowed
                .first()
                .map_or(Value::Null, |first| Value::String((*first).to_owned())),
            Self::Nullable(_) | Self::Any => Value::Null,
        }
    }
}

/// The JSON a model wrote: a bare value, or one value inside a single fenced block. Prose
/// around it, or two blocks, is `NOT_JSON`.
pub fn parse_model_json(text: &str) -> Result<Value, ShapeIssue> {
    let not_json = || ShapeIssue::new("", IssueCode::NotJson);
    let trimmed = text.trim();
    let body = match trimmed.strip_prefix("```") {
        None => trimmed,
        Some(rest) => {
            let (_language, inner) = rest.split_once('\n').ok_or_else(not_json)?;
            let inner = inner.trim_end().strip_suffix("```").ok_or_else(not_json)?;
            if inner.contains("```") {
                return Err(not_json());
            }
            inner
        }
    };
    serde_json::from_str(body).map_err(|_| not_json())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn exam() -> Shape {
        Shape::Object(vec![
            Field::required("title", Shape::Str { max_len: 10 }),
            Field::required(
                "groups",
                Shape::array(
                    Shape::Object(vec![
                        Field::required("kind", Shape::Enum(vec!["a", "b"])),
                        Field::required(
                            "questions",
                            Shape::array(
                                Shape::Object(vec![
                                    Field::required("n", Shape::Int { min: 1, max: 40 }),
                                    Field::optional("note", Shape::nullable(Shape::Bool)),
                                ]),
                                5,
                            ),
                        ),
                    ]),
                    3,
                ),
            ),
        ])
    }

    fn issues(value: &Value) -> Vec<(String, &'static str)> {
        exam()
            .check(value)
            .unwrap_err()
            .into_iter()
            .map(|issue| (issue.path, issue.code.as_str()))
            .collect()
    }

    #[test]
    fn f01_r26_shape_checker_reports_path_and_code() {
        assert_eq!(
            issues(&json!({"groups": []})),
            [("title".into(), "MISSING")]
        );
        assert_eq!(
            issues(&json!({"title": 5, "groups": []})),
            [("title".into(), "WRONG_TYPE")]
        );
        assert_eq!(
            issues(&json!({"title": "x", "groups": [{"kind": "a", "questions": [{"n": 41}]}]})),
            [("groups[0].questions[0].n".into(), "OUT_OF_RANGE")]
        );
        assert_eq!(
            issues(&json!({"title": "x", "groups": [{"kind": "z", "questions": []}]})),
            [("groups[0].kind".into(), "NOT_IN_LIST")]
        );
        assert_eq!(
            issues(&json!({"title": "far too long", "groups": []})),
            [("title".into(), "TOO_LONG")]
        );
        assert_eq!(
            issues(&json!({"title": "x", "groups": [{}, {}, {}, {}]})),
            [("groups".into(), "TOO_MANY")]
        );
        let nested = json!({"title": "x", "groups": [
            {"kind": "a", "questions": []},
            {"kind": "b", "questions": [{"n": 1}, {"n": 2}, {"n": 3}, {"n": "four"}]}
        ]});
        assert_eq!(
            issues(&nested),
            [("groups[1].questions[3].n".into(), "WRONG_TYPE")]
        );
        assert_eq!(
            issues(&json!({"title": "x", "groups": [{"kind": "a", "questions": [{"n": 1.5}]}]})),
            [("groups[0].questions[0].n".into(), "WRONG_TYPE")]
        );
        assert_eq!(issues(&json!([1])), [("".into(), "WRONG_TYPE")]);
    }

    #[test]
    fn f01_r26_shape_checker_drops_extra_fields_and_accepts_a_fence() {
        let value = json!({"title": "x", "extra": "secret", "groups": [
            {"kind": "a", "other": 1, "questions": [{"n": 1, "note": null, "junk": true}]}]});
        let cleaned = exam().check(&value).unwrap();
        assert_eq!(
            cleaned,
            json!({"title": "x", "groups": [
                {"kind": "a", "questions": [{"n": 1, "note": null}]}]})
        );
        assert_eq!(exam().check(&exam().example()).unwrap(), exam().example());
        assert_eq!(
            parse_model_json("```json\n{\"a\": 1}\n```").unwrap(),
            json!({"a": 1})
        );
        assert_eq!(parse_model_json("  {\"a\": 1} ").unwrap(), json!({"a": 1}));
        for bad in [
            "Sure! {\"a\": 1}",
            "```json\n{\"a\": 1}\n```\n```json\n{\"a\": 2}\n```",
            "{\"a\": 1} thanks",
            "```{\"a\": 1}```",
            "",
        ] {
            let issue = parse_model_json(bad).unwrap_err();
            assert_eq!(
                (issue.path.as_str(), issue.code),
                ("", IssueCode::NotJson),
                "{bad}"
            );
        }
    }
}
