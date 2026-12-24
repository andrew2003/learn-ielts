//! `POST /api/v1/activity`: a batch of spans of study time, answered row by row.

use std::collections::HashSet;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::events::NewEvent;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::reply::{Reply, require_key};
use crate::app::AppState;
use crate::identity::profile;
use crate::notify;
use crate::store::activity::{NewInterval, insert};
use crate::store::study_days;
use crate::study;

const MAX_ITEMS: usize = 100;
const MAX_DEVICE_CHARS: usize = 100;
const MAX_REF_TYPE_CHARS: usize = 50;
pub const MAX_SPAN: Duration = Duration::hours(4);
pub const MAX_AGE: Duration = Duration::days(35);
pub const CLOCK_SLACK: Duration = Duration::minutes(2);

const ITEM_FIELDS: [&str; 6] = ["op_id", "device", "from", "to", "kind", "ref"];

fn valid_kind(kind: &str) -> bool {
    let mut chars = kind.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c == '_')
}

fn time_field(
    reader: &mut FieldReader,
    item: &Map<String, Value>,
    prefix: &str,
    field: &str,
) -> Option<OffsetDateTime> {
    let full = format!("{prefix}.{field}");
    let text = reader.string_named(item, field, &full)?;
    let parsed = OffsetDateTime::parse(text, &Rfc3339).ok();
    if parsed.is_none() {
        reader.invalid(&full);
    }
    parsed
}

fn parse_item(reader: &mut FieldReader, index: usize, value: &Value) -> Option<NewInterval> {
    let prefix = format!("items[{index}]");
    let Value::Object(item) = value else {
        reader.invalid(&prefix);
        return None;
    };
    for key in item
        .keys()
        .filter(|key| !ITEM_FIELDS.contains(&key.as_str()))
    {
        reader.extend(vec![FieldError::new(
            &format!("{prefix}.{key}"),
            "UNKNOWN_FIELD",
        )]);
    }
    let op_id = reader
        .string_named(item, "op_id", &format!("{prefix}.op_id"))
        .and_then(|text| {
            let parsed = Uuid::parse_str(text).ok();
            if parsed.is_none() {
                reader.invalid(&format!("{prefix}.op_id"));
            }
            parsed
        });
    let device = reader
        .string_named(item, "device", &format!("{prefix}.device"))
        .and_then(|text| {
            let chars = text.chars().count();
            if (1..=MAX_DEVICE_CHARS).contains(&chars) {
                Some(text.to_owned())
            } else {
                reader.invalid(&format!("{prefix}.device"));
                None
            }
        });
    let from = time_field(reader, item, &prefix, "from");
    let to = time_field(reader, item, &prefix, "to");
    let kind = reader
        .string_named(item, "kind", &format!("{prefix}.kind"))
        .and_then(|text| {
            if valid_kind(text) && text.len() <= 100 {
                Some(text.to_owned())
            } else {
                reader.invalid(&format!("{prefix}.kind"));
                None
            }
        });
    let mut reference = Some((None, None));
    if let Some(value) = item.get("ref") {
        reference = parse_ref(reader, &prefix, value);
    }
    let ((ref_type, ref_id), op_id, device, from, to, kind) =
        (reference?, op_id?, device?, from?, to?, kind?);
    Some(NewInterval {
        op_id,
        device,
        kind,
        ref_type,
        ref_id,
        from,
        to,
    })
}

type Reference = (Option<String>, Option<Uuid>);

fn parse_ref(reader: &mut FieldReader, prefix: &str, value: &Value) -> Option<Reference> {
    let Value::Object(map) = value else {
        reader.invalid(&format!("{prefix}.ref"));
        return None;
    };
    for key in map
        .keys()
        .filter(|key| !["type", "id"].contains(&key.as_str()))
    {
        reader.extend(vec![FieldError::new(
            &format!("{prefix}.ref.{key}"),
            "UNKNOWN_FIELD",
        )]);
    }
    let ref_type = reader
        .string_named(map, "type", &format!("{prefix}.ref.type"))
        .and_then(|text| {
            if (1..=MAX_REF_TYPE_CHARS).contains(&text.chars().count()) {
                Some(text.to_owned())
            } else {
                reader.invalid(&format!("{prefix}.ref.type"));
                None
            }
        });
    let ref_id = reader
        .string_named(map, "id", &format!("{prefix}.ref.id"))
        .and_then(|text| {
            let parsed = Uuid::parse_str(text).ok();
            if parsed.is_none() {
                reader.invalid(&format!("{prefix}.ref.id"));
            }
            parsed
        });
    Some((Some(ref_type?), Some(ref_id?)))
}

fn parse(bytes: &[u8]) -> ApiResult<Vec<NewInterval>> {
    let body = parse_object(bytes, &["items"])?;
    let mut reader = FieldReader::new();
    let items = reader.array(&body, "items");
    let mut parsed = Vec::new();
    if let Some(items) = items {
        if items.is_empty() || items.len() > MAX_ITEMS {
            reader.invalid("items");
        } else {
            for (index, value) in items.iter().enumerate() {
                if let Some(interval) = parse_item(&mut reader, index, value) {
                    parsed.push(interval);
                }
            }
        }
    }
    reader.finish()?;
    Ok(parsed)
}

/// `Some(code)` when the span is refused.
fn refusal(interval: &NewInterval, now: OffsetDateTime) -> Option<&'static str> {
    if interval.from >= interval.to
        || interval.to - interval.from > MAX_SPAN
        || interval.from < now - MAX_AGE
    {
        Some("INVALID_RANGE")
    } else if interval.to > now + CLOCK_SLACK {
        Some("FUTURE_TIME")
    } else {
        None
    }
}

pub async fn record_activity(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let bytes = read_body(request_body).await?;
    let items = parse(&bytes)?;
    let now = state.clock.now();
    let mut applied = Vec::new();
    let mut duplicates = Vec::new();
    let mut rejected = Vec::new();
    let mut seen = HashSet::new();
    let mut spans = Vec::new();
    // Read before the transaction: no call to another service while the lock is held.
    let profile = profile::for_user(&state, caller.user_id, now).await;
    let mut tx = state.pool.begin().await?;
    study_days::lock(&mut tx, caller.user_id)
        .await
        .map_err(store_error)?;
    let learner = study::learner(&mut tx, caller.user_id, &profile, now).await?;
    for interval in &items {
        if let Some(code) = refusal(interval, now) {
            rejected.push(json!({"op_id": interval.op_id, "code": code}));
            continue;
        }
        if !seen.insert(interval.op_id) {
            duplicates.push(interval.op_id);
            continue;
        }
        let stored = insert(&mut tx, caller.user_id, interval, &learner.tz, now)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "cannot store the activity span");
                ApiError::from(Problem::internal())
            })?;
        if !stored {
            duplicates.push(interval.op_id);
            continue;
        }
        state
            .outbox
            .enqueue(
                &mut tx,
                NewEvent {
                    name: "learning.activity.recorded.v1".to_owned(),
                    payload: json!({
                        "user_id": caller.user_id,
                        "kind": interval.kind,
                        "from": interval.from.format(&Rfc3339).unwrap_or_default(),
                        "to": interval.to.format(&Rfc3339).unwrap_or_default(),
                        "device": interval.device,
                    }),
                    user_id: Some(caller.user_id),
                    trace_id: common::trace::current(),
                },
            )
            .await?;
        applied.push(interval.op_id);
        spans.push((interval.from, interval.to));
    }
    if !spans.is_empty() {
        study::refresh(&mut tx, caller.user_id, &learner, spans, now).await?;
        notify::cancel_if_studied(&mut tx, caller.user_id, &learner, now).await?;
    }
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"applied": applied, "duplicates": duplicates, "rejected": rejected}),
    )
    .into_response())
}
