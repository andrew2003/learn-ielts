//! The four job operations of the contract.

use std::sync::Arc;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use common::problem::{FieldError, Problem, code};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::caller::{ServiceCaller, UserCaller};
use super::error::{ApiError, ApiResult, problems};
use crate::app::AppState;
use crate::domain::kinds::{Priority, kind_info, priority_allowed};
use crate::store::assign::assign;
use crate::store::jobs::{self, Cancelled, Created, NewJob, ResultLookup, Shadow};

/// The services that may create jobs.
pub const REQUESTERS: [&str; 3] = ["content", "practice", "learning"];
pub const MAX_INPUT_BYTES: usize = 64 * 1024;
/// The input plus the other fields of the body.
const MAX_BODY_BYTES: usize = MAX_INPUT_BYTES + 4 * 1024;
const MAX_DEDUPE_KEY_CHARS: usize = 200;
const MAX_RESOURCE_TYPE_CHARS: usize = 64;
const IDEMPOTENCY_KEY_HEADER: &str = "Idempotency-Key";
const FIELDS: [&str; 6] = [
    "kind",
    "priority",
    "dedupe_key",
    "resource",
    "user_id",
    "input",
];

pub fn idempotency_key(headers: &HeaderMap) -> ApiResult<Uuid> {
    headers
        .get(IDEMPOTENCY_KEY_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| Uuid::parse_str(text.trim()).ok())
        .ok_or_else(|| {
            ApiError::from(Problem::new(
                StatusCode::BAD_REQUEST,
                code::IDEMPOTENCY_KEY_REQUIRED,
                "An Idempotency-Key header with a UUID is required.",
            ))
        })
}

/// A path id. One that is not a UUID names nothing, so it is a plain 404.
fn path_id(text: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(text).map_err(|_| ApiError::not_found())
}

pub async fn read_body(body: Body) -> ApiResult<Bytes> {
    axum::body::to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|_| problems::too_large())
}

struct Parsed {
    kind: String,
    priority: Priority,
    dedupe_key: Option<String>,
    resource_type: String,
    resource_id: Uuid,
    user_id: Option<Uuid>,
    input: Value,
}

fn parse_uuid(value: &Value) -> Option<Uuid> {
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

fn parse_body(bytes: &[u8]) -> ApiResult<Parsed> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ApiError::from(Problem::bad_request("The body is not valid JSON.")))?;
    let Value::Object(map) = value else {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            "body", "INVALID",
        )])));
    };
    let mut errors: Vec<FieldError> = map
        .keys()
        .filter(|key| !FIELDS.contains(&key.as_str()))
        .map(|key| FieldError::new(key, "UNKNOWN_FIELD"))
        .collect();
    let mut bad = |field: &str, code: &str| errors.push(FieldError::new(field, code));

    let kind = match map.get("kind") {
        None => {
            bad("kind", "REQUIRED");
            None
        }
        Some(Value::String(name)) => {
            if kind_info(name).is_none() {
                return Err(problems::unknown_kind());
            }
            Some(name.clone())
        }
        Some(_) => {
            bad("kind", "INVALID");
            None
        }
    };
    let priority = match map.get("priority") {
        None => {
            bad("priority", "REQUIRED");
            None
        }
        Some(Value::String(text)) => {
            let parsed = Priority::parse(text).filter(|priority| {
                kind.as_deref()
                    .is_none_or(|name| priority_allowed(name, *priority))
            });
            if parsed.is_none() {
                bad("priority", "INVALID");
            }
            parsed
        }
        Some(_) => {
            bad("priority", "INVALID");
            None
        }
    };
    let dedupe_key = match map.get("dedupe_key") {
        None => None,
        Some(Value::String(text)) if (1..=MAX_DEDUPE_KEY_CHARS).contains(&text.chars().count()) => {
            Some(text.clone())
        }
        Some(_) => {
            bad("dedupe_key", "INVALID");
            None
        }
    };
    let user_id = match map.get("user_id") {
        None | Some(Value::Null) => None,
        Some(other) => {
            let parsed = parse_uuid(other);
            if parsed.is_none() {
                bad("user_id", "INVALID");
            }
            parsed
        }
    };
    let resource = match map.get("resource") {
        None => {
            bad("resource", "REQUIRED");
            None
        }
        Some(Value::Object(inner)) => {
            let unknown = inner.keys().any(|key| key != "type" && key != "id");
            let kind = inner
                .get("type")
                .and_then(Value::as_str)
                .filter(|text| (1..=MAX_RESOURCE_TYPE_CHARS).contains(&text.chars().count()));
            let id = inner.get("id").and_then(parse_uuid);
            match (unknown, kind, id) {
                (false, Some(kind), Some(id)) => Some((kind.to_owned(), id)),
                _ => {
                    bad("resource", "INVALID");
                    None
                }
            }
        }
        Some(_) => {
            bad("resource", "INVALID");
            None
        }
    };
    let input = match map.get("input") {
        None => {
            bad("input", "REQUIRED");
            None
        }
        Some(inner @ Value::Object(_)) => {
            let size = serde_json::to_vec(inner).map_or(usize::MAX, |bytes| bytes.len());
            if size > MAX_INPUT_BYTES {
                return Err(problems::too_large());
            }
            Some(inner.clone())
        }
        Some(_) => {
            bad("input", "INVALID");
            None
        }
    };
    match (kind, priority, resource, input, errors.is_empty()) {
        (Some(kind), Some(priority), Some((resource_type, resource_id)), Some(input), true) => {
            Ok(Parsed {
                kind,
                priority,
                dedupe_key,
                resource_type,
                resource_id,
                user_id,
                input,
            })
        }
        _ => Err(ApiError::from(Problem::validation(errors))),
    }
}

fn head_json(head: &jobs::JobHead) -> Value {
    json!({
        "job_id": head.id,
        "state": head.state,
        "profile_version": head.profile_version,
    })
}

/// `POST /internal/v1/jobs`.
pub async fn create_job(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    if !REQUESTERS.contains(&caller.service.as_str()) {
        return Err(ApiError::forbidden());
    }
    let key = idempotency_key(&headers)?;
    let bytes = read_body(body).await?;
    let parsed = parse_body(&bytes)?;
    let info = kind_info(&parsed.kind).ok_or_else(problems::unknown_kind)?;
    let assigned = if info.capability.needs_profile() {
        Some(
            assign(&state.pool, &parsed.kind, parsed.user_id)
                .await?
                .ok_or_else(problems::no_profile)?,
        )
    } else {
        None
    };
    let (profile, fallback, shadow) = assigned.map_or((None, None, None), |assigned| {
        (Some(assigned.profile), assigned.fallback, assigned.shadow)
    });
    let new = NewJob {
        id: state.ids.next_id(),
        kind: parsed.kind,
        priority: parsed.priority,
        requested_by: caller.service,
        user_id: parsed.user_id,
        resource_type: parsed.resource_type,
        resource_id: parsed.resource_id,
        dedupe_key: parsed.dedupe_key,
        idempotency_key: key,
        request_hash: Sha256::digest(&bytes).to_vec(),
        input: parsed.input,
        profile,
        fallback,
        shadow: shadow.map(|profile| Shadow {
            id: state.ids.next_id(),
            profile,
        }),
        trace_id: common::trace::current(),
        now: state.clock.now(),
    };
    match jobs::create(&state.pool, &new).await? {
        Created::New(head) => {
            state.wake.notify_one();
            Ok((StatusCode::ACCEPTED, Json(head_json(&head))).into_response())
        }
        Created::Existing(head) => {
            Ok((StatusCode::ACCEPTED, Json(head_json(&head))).into_response())
        }
        Created::Mismatch => Err(problems::key_reused()),
    }
}

/// `GET /api/v1/jobs/{job_id}`.
pub async fn get_job(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(job_id): Path<String>,
) -> ApiResult<Response> {
    let id = path_id(&job_id)?;
    let row = jobs::find_for_user(&state.pool, id, caller.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(row.to_json()).into_response())
}

/// `POST /api/v1/jobs/{job_id}/cancel`.
pub async fn cancel_job(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> ApiResult<Response> {
    idempotency_key(&headers)?;
    let id = path_id(&job_id)?;
    let outcome = jobs::cancel(
        &state.pool,
        &state.outbox,
        id,
        caller.user_id,
        state.clock.now(),
    )
    .await?;
    match outcome {
        Cancelled::NotFound => Err(ApiError::not_found()),
        Cancelled::AlreadyDone => Err(problems::already_done()),
        Cancelled::Done(row) => Ok((StatusCode::ACCEPTED, Json(row.to_json())).into_response()),
    }
}

/// `GET /internal/v1/jobs/{job_id}/result`.
pub async fn get_job_result(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    Path(job_id): Path<String>,
) -> ApiResult<Response> {
    let id = path_id(&job_id)?;
    match jobs::result_for_service(&state.pool, id, &caller.service).await? {
        ResultLookup::NotFound => Err(ApiError::not_found()),
        ResultLookup::NotReady { state, failure } => {
            Ok(problems::not_ready(&state, failure.as_deref()))
        }
        ResultLookup::Found(result) => Ok(Json(result).into_response()),
    }
}
