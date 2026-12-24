//! Labels of a test (F01-R10, F01-R23): which one is shown, what a person may set, and what a
//! classification result may write. Every code is parsed strictly against the fixed lists; the
//! `resolve_*` fallbacks (`general`, `OTH-00`) are never used here.

use common::problem::FieldError;
use common::taxonomy::{Accent, ListeningContext, QuestionType, Skill as ListSkill, Topic};
use serde_json::{Map, Value};

use super::review::Visibility;

pub const FIELD_TOPIC: &str = "topic";
pub const FIELD_CONTEXT: &str = "context";
pub const FIELD_ACCENT: &str = "accent";
pub const FIELD_QUESTION_TYPE: &str = "question_type";

pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_NEEDS_CHECK: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelSource {
    User,
    Ai,
    /// The type the import recognised in the questions.
    Import,
}

impl LabelSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Ai => "ai",
            Self::Import => "import",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub value: String,
    pub source: LabelSource,
}

/// The label that is shown: the person's own, else the AI's.
pub fn effective(user: Option<&str>, ai: Option<&str>) -> Option<Label> {
    match (user, ai) {
        (Some(value), _) => Some(Label {
            value: value.to_owned(),
            source: LabelSource::User,
        }),
        (None, Some(value)) => Some(Label {
            value: value.to_owned(),
            source: LabelSource::Ai,
        }),
        (None, None) => None,
    }
}

/// `None` is the whole label written as JSON `null`.
pub fn label_json(label: Option<&Label>) -> Value {
    match label {
        Some(label) => serde_json::json!({"value": label.value, "source": label.source.as_str()}),
        None => Value::Null,
    }
}

/// What a person asks to do with one label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change<T> {
    Keep,
    Clear,
    Set(T),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartChange {
    pub index: usize,
    pub part: i16,
    pub context: Change<ListeningContext>,
    pub accent: Change<Accent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupChange {
    pub index: usize,
    pub first_question: i16,
    pub question_type: Change<QuestionType>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestUpdate {
    pub title: Option<String>,
    pub visibility: Option<Visibility>,
    pub topic: Change<Topic>,
    pub parts: Vec<PartChange>,
    pub groups: Vec<GroupChange>,
}

fn unknown_members(
    map: &Map<String, Value>,
    allowed: &[&str],
    at: &str,
    errors: &mut Vec<FieldError>,
) {
    for key in map.keys().filter(|key| !allowed.contains(&key.as_str())) {
        let field = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
        errors.push(FieldError::new(&field, "UNKNOWN_FIELD"));
    }
}

/// A member that is absent (`Keep`), `null` (`Clear`) or a code that `parse` accepts.
fn change<T>(
    map: &Map<String, Value>,
    name: &str,
    field: &str,
    parse: impl Fn(&str) -> Option<T>,
    errors: &mut Vec<FieldError>,
) -> Change<T> {
    match map.get(name) {
        None => Change::Keep,
        Some(Value::Null) => Change::Clear,
        Some(Value::String(code)) => match parse(code) {
            Some(value) => Change::Set(value),
            None => {
                errors.push(FieldError::new(field, "INVALID"));
                Change::Keep
            }
        },
        Some(_) => {
            errors.push(FieldError::new(field, "INVALID"));
            Change::Keep
        }
    }
}

fn small(value: &Value, range: std::ops::RangeInclusive<i64>) -> Option<i16> {
    value
        .as_i64()
        .filter(|n| range.contains(n))
        .and_then(|n| i16::try_from(n).ok())
}

/// The body of `PATCH /api/v1/tests/{test_id}` after the top-level members were checked.
pub fn parse_update(map: &Map<String, Value>) -> Result<TestUpdate, Vec<FieldError>> {
    let mut errors = Vec::new();
    let title = match map.get("title") {
        None => None,
        Some(Value::String(text))
            if (1..=MAX_TITLE_CHARS).contains(&text.trim().chars().count()) =>
        {
            Some(text.trim().to_owned())
        }
        Some(_) => {
            errors.push(FieldError::new("title", "INVALID"));
            None
        }
    };
    let visibility = match map.get("visibility") {
        None => None,
        Some(value) => {
            let parsed = value.as_str().and_then(Visibility::parse);
            if parsed.is_none() {
                errors.push(FieldError::new("visibility", "INVALID"));
            }
            parsed
        }
    };
    let mut update = TestUpdate {
        title,
        visibility,
        topic: Change::Keep,
        parts: Vec::new(),
        groups: Vec::new(),
    };
    match map.get("labels") {
        None => {}
        Some(Value::Object(labels)) => {
            unknown_members(labels, &["topic", "parts", "groups"], "labels", &mut errors);
            update.topic = change(labels, "topic", "labels.topic", Topic::parse, &mut errors);
            update.parts = parse_parts(labels.get("parts"), &mut errors);
            update.groups = parse_groups(labels.get("groups"), &mut errors);
        }
        Some(_) => errors.push(FieldError::new("labels", "INVALID")),
    }
    if errors.is_empty() {
        Ok(update)
    } else {
        Err(errors)
    }
}

fn items<'a>(value: Option<&'a Value>, field: &str, errors: &mut Vec<FieldError>) -> &'a [Value] {
    match value {
        None => &[],
        Some(Value::Array(list)) if list.len() <= 40 => list,
        Some(Value::Array(_)) => {
            errors.push(FieldError::new(field, "TOO_MANY"));
            &[]
        }
        Some(_) => {
            errors.push(FieldError::new(field, "INVALID"));
            &[]
        }
    }
}

fn parse_parts(value: Option<&Value>, errors: &mut Vec<FieldError>) -> Vec<PartChange> {
    let mut out = Vec::new();
    for (index, item) in items(value, "labels.parts", errors).iter().enumerate() {
        let at = format!("labels.parts[{index}]");
        let Value::Object(map) = item else {
            errors.push(FieldError::new(&at, "INVALID"));
            continue;
        };
        unknown_members(map, &["part", "context", "accent"], &at, errors);
        let part = match map.get("part").and_then(|v| small(v, 1..=4)) {
            Some(part) => part,
            None => {
                errors.push(FieldError::new(&format!("{at}.part"), "INVALID"));
                continue;
            }
        };
        out.push(PartChange {
            index,
            part,
            context: change(
                map,
                "context",
                &format!("{at}.context"),
                ListeningContext::parse,
                errors,
            ),
            accent: change(
                map,
                "accent",
                &format!("{at}.accent"),
                Accent::parse,
                errors,
            ),
        });
    }
    out
}

fn parse_groups(value: Option<&Value>, errors: &mut Vec<FieldError>) -> Vec<GroupChange> {
    let mut out = Vec::new();
    for (index, item) in items(value, "labels.groups", errors).iter().enumerate() {
        let at = format!("labels.groups[{index}]");
        let Value::Object(map) = item else {
            errors.push(FieldError::new(&at, "INVALID"));
            continue;
        };
        unknown_members(map, &["first_question", "question_type"], &at, errors);
        let first_question = match map.get("first_question").and_then(|v| small(v, 1..=40)) {
            Some(number) => number,
            None => {
                errors.push(FieldError::new(&format!("{at}.first_question"), "INVALID"));
                continue;
            }
        };
        out.push(GroupChange {
            index,
            first_question,
            question_type: change(
                map,
                "question_type",
                &format!("{at}.question_type"),
                |slug| QuestionType::parse(ListSkill::Listening, slug),
                errors,
            ),
        });
    }
    out
}

/// A label and how sure the model was.
#[derive(Debug, Clone, PartialEq)]
pub struct Scored<T> {
    pub value: T,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartPlan {
    pub part: i16,
    pub context: Option<Scored<ListeningContext>>,
    pub accent: Option<Scored<Accent>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupPlan {
    pub position: i32,
    pub question_type: Option<Scored<QuestionType>>,
}

/// What a `classify@1` output may write. A value that is not on the list is not here: its path
/// is in `dropped`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassifyPlan {
    pub topic: Option<Scored<Topic>>,
    pub parts: Vec<PartPlan>,
    pub groups: Vec<GroupPlan>,
    pub dropped: Vec<String>,
}

fn scored<T>(
    node: &Value,
    path: &str,
    parse: impl Fn(&str) -> Option<T>,
    dropped: &mut Vec<String>,
) -> Option<Scored<T>> {
    if node.is_null() {
        return None;
    }
    let value = node.get("value").and_then(Value::as_str).and_then(parse);
    match value {
        Some(value) => Some(Scored {
            value,
            confidence: node
                .get("confidence")
                .and_then(Value::as_f64)
                .filter(|c| (0.0..=1.0).contains(c))
                .map(|c| c as f32),
        }),
        None => {
            dropped.push(path.to_owned());
            None
        }
    }
}

/// Reads a `classify@1` output. `parts` and `groups` are the parts and the group positions of
/// the version; an entry for another number is dropped.
pub fn plan_classification(output: &Value, parts: &[i32], group_positions: &[i32]) -> ClassifyPlan {
    let mut plan = ClassifyPlan::default();
    if let Some(node) = output.get("topic") {
        plan.topic = scored(node, "topic", Topic::parse, &mut plan.dropped);
    }
    for entry in output
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let number = entry.get("part").and_then(Value::as_i64);
        let known = number
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| parts.contains(n))
            .and_then(|n| i16::try_from(n).ok());
        let Some(part) = known else {
            plan.dropped.push(format!("parts[{}]", number.unwrap_or(0)));
            continue;
        };
        let at = format!("parts[{part}]");
        let context = entry.get("context").and_then(|node| {
            scored(
                node,
                &format!("{at}.context"),
                ListeningContext::parse,
                &mut plan.dropped,
            )
        });
        let accent = entry.get("accent").and_then(|node| {
            scored(
                node,
                &format!("{at}.accent"),
                Accent::parse,
                &mut plan.dropped,
            )
        });
        plan.parts.push(PartPlan {
            part,
            context,
            accent,
        });
    }
    for entry in output
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let number = entry.get("group").and_then(Value::as_i64);
        let known = number
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| group_positions.contains(n));
        let Some(position) = known else {
            plan.dropped
                .push(format!("groups[{}]", number.unwrap_or(0)));
            continue;
        };
        let question_type = entry.get("question_type").and_then(|node| {
            scored(
                node,
                &format!("groups[{position}].question_type"),
                |slug| QuestionType::parse(ListSkill::Listening, slug),
                &mut plan.dropped,
            )
        });
        plan.groups.push(GroupPlan {
            position,
            question_type,
        });
    }
    plan
}

/// The paths a result calls unsure plus the values that were dropped, without repeats.
pub fn needs_check_paths(warning_paths: &[String], dropped: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for path in warning_paths.iter().chain(dropped) {
        if !paths.contains(path) && path.chars().count() <= 60 {
            paths.push(path.clone());
        }
    }
    paths.truncate(MAX_NEEDS_CHECK);
    paths
}

/// What the library says about the classification of a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classification {
    None,
    Pending,
    Done,
    NeedsCheck,
}

impl Classification {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pending => "pending",
            Self::Done => "done",
            Self::NeedsCheck => "needs_check",
        }
    }

    /// From the state of one job row and whether it left values to check.
    pub fn of_job(state: &str, needs_check: bool) -> Self {
        match state {
            "new" | "waiting" => Self::Pending,
            "failed" => Self::NeedsCheck,
            "done" if needs_check => Self::NeedsCheck,
            "done" => Self::Done,
            _ => Self::None,
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Done => 1,
            Self::NeedsCheck => 2,
            Self::Pending => 3,
        }
    }

    /// Several jobs of one test: waiting beats a check to do, which beats done.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(value: &Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn f01_r23_the_label_of_a_person_wins_over_the_ai() {
        assert_eq!(
            effective(Some("travel_tourism"), Some("education")),
            Some(Label {
                value: "travel_tourism".to_owned(),
                source: LabelSource::User
            })
        );
        assert_eq!(
            effective(None, Some("education")).map(|l| l.source),
            Some(LabelSource::Ai)
        );
        assert_eq!(effective(None, None), None);
    }

    #[test]
    fn f01_r23_an_update_is_read_strictly() {
        let ok = parse_update(&body(&json!({
            "title": " New title ",
            "labels": {
                "topic": "education",
                "parts": [{"part": 1, "context": null, "accent": "british"}],
                "groups": [{"first_question": 1, "question_type": "form_completion"}]
            }
        })))
        .unwrap();
        assert_eq!(ok.title.as_deref(), Some("New title"));
        assert_eq!(ok.topic, Change::Set(Topic::Education));
        assert_eq!(ok.parts[0].context, Change::Clear);
        assert_eq!(ok.parts[0].accent, Change::Set(Accent::British));
        assert_eq!(
            ok.groups[0].question_type,
            Change::Set(QuestionType::ListeningFormCompletion)
        );
    }

    #[test]
    fn f01_r20_unknown_codes_and_members_are_refused_with_their_path() {
        let cases = [
            (
                json!({"labels": {"topic": "sports"}}),
                "labels.topic",
                "INVALID",
            ),
            (
                json!({"labels": {"groups": [{"first_question": 1, "question_type": "true_false_not_given"}]}}),
                "labels.groups[0].question_type",
                "INVALID",
            ),
            (
                json!({"labels": {"parts": [{"part": 9, "accent": "british"}]}}),
                "labels.parts[0].part",
                "INVALID",
            ),
            (
                json!({"labels": {"colour": "red"}}),
                "labels.colour",
                "UNKNOWN_FIELD",
            ),
            (json!({"title": ""}), "title", "INVALID"),
            (json!({"labels": 3}), "labels", "INVALID"),
            (
                json!({"labels": {"parts": [{"part": 1, "accent": "klingon"}]}}),
                "labels.parts[0].accent",
                "INVALID",
            ),
        ];
        for (input, field, code) in cases {
            let errors = parse_update(&body(&input)).unwrap_err();
            assert!(
                errors.iter().any(|e| e.field == field && e.code == code),
                "{input}: {errors:?}"
            );
        }
    }

    #[test]
    fn f01_r10_a_result_never_writes_a_value_that_is_not_on_the_list() {
        let output = json!({
            "topic": {"value": "sports", "confidence": 0.9},
            "parts": [
                {"part": 1, "context": {"value": "social_dialogue", "confidence": 0.95},
                 "accent": {"value": "martian", "confidence": 0.9}},
                {"part": 7, "context": {"value": "social_dialogue", "confidence": 0.9}}
            ],
            "groups": [
                {"group": 1, "question_type": {"value": "form_completion", "confidence": 1.4}},
                {"group": 2, "question_type": {"value": "matching_headings", "confidence": 0.9}},
                {"group": 9, "question_type": {"value": "matching", "confidence": 0.9}}
            ]
        });
        let plan = plan_classification(&output, &[1, 2], &[1, 2]);
        assert_eq!(plan.topic, None);
        assert_eq!(plan.parts.len(), 1);
        assert_eq!(
            plan.parts[0].context.as_ref().map(|c| c.value),
            Some(ListeningContext::SocialDialogue)
        );
        assert_eq!(plan.parts[0].accent, None);
        assert_eq!(
            plan.groups[0].question_type.as_ref().map(|c| c.confidence),
            Some(None)
        );
        assert_eq!(plan.groups[1].question_type, None);
        assert_eq!(
            plan.dropped,
            [
                "topic",
                "parts[1].accent",
                "parts[7]",
                "groups[2].question_type",
                "groups[9]"
            ]
        );
    }

    #[test]
    fn f01_r10_needs_check_lists_each_path_once() {
        let paths = needs_check_paths(
            &["topic".to_owned(), "groups[1].question_type".to_owned()],
            &["topic".to_owned(), "parts[2]".to_owned()],
        );
        assert_eq!(paths, ["topic", "groups[1].question_type", "parts[2]"]);
    }

    #[test]
    fn f01_r10_classification_of_a_test_follows_its_jobs() {
        let waiting = Classification::of_job("waiting", false);
        let done = Classification::of_job("done", false);
        let unsure = Classification::of_job("done", true);
        let failed = Classification::of_job("failed", false);
        assert_eq!(waiting, Classification::Pending);
        assert_eq!(done, Classification::Done);
        assert_eq!(unsure, Classification::NeedsCheck);
        assert_eq!(failed, Classification::NeedsCheck);
        assert_eq!(Classification::None.merge(done), Classification::Done);
        assert_eq!(done.merge(unsure), Classification::NeedsCheck);
        assert_eq!(unsure.merge(waiting), Classification::Pending);
        assert_eq!(Classification::None.as_str(), "none");
    }
}
