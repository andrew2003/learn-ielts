//! Create an attempt, read its status and content, take the lease.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::body::{SMALL_BODY_BYTES, field_error, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::gate;
use super::idempotent::{self, Call, Reply};
use super::views;
use crate::app::AppState;
use crate::content::ContentError;
use crate::domain::lease;
use crate::domain::practice::{
    self, FLAG_GROUP_SELECTION, MAX_POSITIONS, Options, Reveal, TIMER_MAX_MS, TIMER_MIN_MS,
};
use crate::domain::snapshot::Snapshot;
use crate::store::attempts::{self, InsertError, NewAttempt, NewPractice};
use crate::store::{annotations, clock, reveals, save, snapshots};

const DEVICE_NAME_MAX: usize = 100;

pub(super) fn device_name_of(
    raw: Option<&Value>,
    field: &str,
    errors: &mut Vec<FieldError>,
) -> Option<String> {
    let Some(Value::String(text)) = raw else {
        let code = if raw.is_none() { "REQUIRED" } else { "INVALID" };
        errors.push(FieldError::new(field, code));
        return None;
    };
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > DEVICE_NAME_MAX
        || trimmed.chars().any(char::is_control)
    {
        errors.push(FieldError::new(field, "INVALID"));
        return None;
    }
    Some(trimmed.to_owned())
}

enum Target {
    Section,
    Groups(Vec<u32>),
}

struct CreateRequest {
    section_id: Uuid,
    device_name: String,
    /// `Some` for a practice attempt.
    practice: Option<Options>,
    target: Target,
}

/// `options.timer_ms`: a whole number of milliseconds in the allowed range.
pub(super) fn timer_of(raw: &Value, errors: &mut Vec<FieldError>) -> Option<i32> {
    match raw.as_i64() {
        None => {
            errors.push(FieldError::new("options.timer_ms", "INVALID"));
            None
        }
        Some(timer) if !(TIMER_MIN_MS..=TIMER_MAX_MS).contains(&timer) => {
            errors.push(FieldError::new("options.timer_ms", "OUT_OF_RANGE"));
            None
        }
        Some(timer) => i32::try_from(timer).ok(),
    }
}

pub(super) fn reveal_of(raw: &Value, field: &str, errors: &mut Vec<FieldError>) -> Option<Reveal> {
    let parsed = raw.as_str().and_then(Reveal::parse);
    if parsed.is_none() {
        errors.push(FieldError::new(field, "INVALID"));
    }
    parsed
}

fn positions_of(raw: Option<&Value>, errors: &mut Vec<FieldError>) -> Option<Vec<u32>> {
    let field = "target.positions";
    let Some(Value::Array(items)) = raw else {
        let code = if raw.is_none() { "REQUIRED" } else { "INVALID" };
        errors.push(FieldError::new(field, code));
        return None;
    };
    if items.is_empty() || items.len() > MAX_POSITIONS {
        errors.push(FieldError::new(field, "INVALID"));
        return None;
    }
    let mut positions = Vec::with_capacity(items.len());
    for item in items {
        match item.as_u64().filter(|number| *number >= 1) {
            Some(number) => match u32::try_from(number) {
                Ok(number) => positions.push(number),
                Err(_) => {
                    errors.push(FieldError::new(field, "INVALID"));
                    return None;
                }
            },
            None => {
                errors.push(FieldError::new(field, "INVALID"));
                return None;
            }
        }
    }
    let distinct: BTreeSet<u32> = positions.iter().copied().collect();
    if distinct.len() != positions.len() {
        errors.push(FieldError::new(field, "DUPLICATE"));
        return None;
    }
    Some(positions)
}

fn parse_create(bytes: &[u8]) -> ApiResult<CreateRequest> {
    let map = parse_object(bytes, &["mode", "target", "options"])?;
    let mut errors = Vec::new();
    let practice = match map.get("mode").and_then(Value::as_str) {
        Some("exam") => false,
        Some("practice") => true,
        Some(_) => {
            errors.push(FieldError::new("mode", "INVALID"));
            false
        }
        None => {
            let code = if map.contains_key("mode") {
                "INVALID"
            } else {
                "REQUIRED"
            };
            errors.push(FieldError::new("mode", code));
            false
        }
    };
    let mut section_id = None;
    let mut target_kind = Target::Section;
    if let Some(target) = nested(&map, "target", &["type", "id", "positions"], &mut errors) {
        let groups = match target.get("type").and_then(Value::as_str) {
            Some("section") => false,
            Some("question_groups") if practice => true,
            Some("question_groups") => {
                errors.push(problems::not_allowed_in_exam("target.type"));
                false
            }
            _ => {
                errors.push(FieldError::new("target.type", "INVALID"));
                false
            }
        };
        if groups {
            if let Some(positions) = positions_of(target.get("positions"), &mut errors) {
                target_kind = Target::Groups(positions);
            }
        } else if target.contains_key("positions")
            && target.get("type").and_then(Value::as_str) == Some("section")
        {
            errors.push(FieldError::new("target.positions", "UNKNOWN_FIELD"));
        }
        section_id = target
            .get("id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok());
        if section_id.is_none() {
            errors.push(FieldError::new("target.id", "INVALID"));
        }
    }
    let mut device_name = None;
    let mut options = Options {
        reveal: Reveal::AfterGroup,
        timer_ms: None,
    };
    if let Some(found) = nested(
        &map,
        "options",
        &["device_name", "timer_ms", "reveal"],
        &mut errors,
    ) {
        device_name = device_name_of(found.get("device_name"), "options.device_name", &mut errors);
        for (name, raw) in [
            ("timer_ms", found.get("timer_ms")),
            ("reveal", found.get("reveal")),
        ] {
            let Some(raw) = raw else { continue };
            if !practice {
                errors.push(problems::not_allowed_in_exam(&format!("options.{name}")));
            } else if name == "timer_ms" {
                options.timer_ms = timer_of(raw, &mut errors);
            } else if let Some(reveal) = reveal_of(raw, "options.reveal", &mut errors) {
                options.reveal = reveal;
            }
        }
    }
    match (section_id, device_name) {
        (Some(section_id), Some(device_name)) if errors.is_empty() => Ok(CreateRequest {
            section_id,
            device_name,
            practice: practice.then_some(options),
            target: target_kind,
        }),
        _ => Err(ApiError::from(Problem::validation(errors))),
    }
}

/// A required object member whose keys are all in `allowed`.
pub(super) fn nested<'a>(
    map: &'a Map<String, Value>,
    name: &str,
    allowed: &[&str],
    errors: &mut Vec<FieldError>,
) -> Option<&'a Map<String, Value>> {
    match map.get(name) {
        None => {
            errors.push(FieldError::new(name, "REQUIRED"));
            None
        }
        Some(Value::Object(inner)) => {
            for key in inner.keys().filter(|key| !allowed.contains(&key.as_str())) {
                errors.push(FieldError::new(&format!("{name}.{key}"), "UNKNOWN_FIELD"));
            }
            Some(inner)
        }
        Some(_) => {
            errors.push(FieldError::new(name, "INVALID"));
            None
        }
    }
}

pub(super) fn content_error(error: ContentError) -> ApiError {
    match error {
        ContentError::NotFound => ApiError::not_found(),
        ContentError::Withdrawn => problems::test_withdrawn(),
        ContentError::NotAllowed(reasons) => problems::exam_not_allowed(&reasons),
        ContentError::Unavailable => ApiError::from(Problem::unavailable()),
    }
}

fn new_token() -> ApiResult<String> {
    lease::new_token().ok_or_else(|| {
        tracing::error!("the system has no randomness for a lease token");
        ApiError::from(Problem::internal())
    })
}

/// `POST /api/v1/attempts`
pub async fn create_attempt(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: "/api/v1/attempts",
        headers: &headers,
        body: &bytes,
        replay_created_as_ok: true,
    };
    idempotent::run(&state, call, || create(&state, caller.user_id, &bytes)).await
}

async fn create(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let request = parse_create(bytes)?;
    if request.practice.is_none()
        && let Some(open) = attempts::open_exam(&mut *state.pool.acquire().await?, user_id).await?
    {
        return Err(problems::active_attempt_exists(open));
    }
    let raw = state
        .content
        .snapshot(user_id, request.section_id)
        .await
        .map_err(content_error)?;
    let snapshot = Snapshot::from_value(raw)
        .filter(|snapshot| snapshot.section_id == request.section_id)
        .ok_or_else(|| {
            tracing::error!("content sent a snapshot of the wrong shape or section");
            ApiError::from(Problem::unavailable())
        })?;
    let problems_found = snapshot.exam_problems();
    if !problems_found.is_empty() {
        let reasons: Vec<String> = problems_found
            .iter()
            .map(|code| (*code).to_owned())
            .collect();
        return Err(problems::exam_not_allowed(&reasons));
    }
    let Some(options) = request.practice else {
        return insert_attempt(state, user_id, &snapshot, request.device_name, None).await;
    };
    let start = match request.target {
        Target::Section => PracticeStart {
            snapshot,
            selection: None,
            options,
            retake_of: None,
            flags: Vec::new(),
        },
        Target::Groups(positions) => {
            let chosen = practice::select_groups(&snapshot, &positions)
                .ok_or_else(|| field_error("target.positions", "INVALID"))?;
            PracticeStart {
                snapshot: chosen,
                selection: Some(json!({"type": "question_groups", "positions": positions})),
                options,
                retake_of: None,
                flags: vec![FLAG_GROUP_SELECTION.to_owned()],
            }
        }
    };
    insert_practice(state, user_id, request.device_name, start).await
}

/// A practice attempt to be written.
pub(super) struct PracticeStart {
    pub snapshot: Snapshot,
    pub selection: Option<Value>,
    pub options: Options,
    pub retake_of: Option<Uuid>,
    pub flags: Vec<String>,
}

pub(super) async fn insert_practice(
    state: &AppState,
    user_id: Uuid,
    device_name: String,
    start: PracticeStart,
) -> ApiResult<Reply> {
    let practice = NewPractice {
        selection: start.selection,
        options: start.options.to_value(),
        retake_of: start.retake_of,
        flags: start.flags,
    };
    insert_attempt(state, user_id, &start.snapshot, device_name, Some(practice)).await
}

async fn insert_attempt(
    state: &AppState,
    user_id: Uuid,
    snapshot: &Snapshot,
    device_name: String,
    practice: Option<NewPractice>,
) -> ApiResult<Reply> {
    let token = new_token()?;
    let now = state.clock.now();
    let id = state.ids.next_id();
    let mut tx = state.pool.begin().await?;
    let inserted = attempts::insert_attempt(
        &mut tx,
        &NewAttempt {
            id,
            user_id,
            skill: snapshot.skill,
            section_id: snapshot.section_id,
            version_id: snapshot.version_id,
            test_id: snapshot.test_id,
            lease_hash: lease::hash(&token),
            device_name,
            now,
            practice,
        },
    )
    .await;
    match inserted {
        Ok(()) => {}
        Err(InsertError::OpenExamExists) => {
            drop(tx);
            let open = attempts::open_exam(&mut *state.pool.acquire().await?, user_id).await?;
            return Err(match open {
                Some(open) => problems::active_attempt_exists(open),
                None => ApiError::from(Problem::unavailable()),
            });
        }
        Err(InsertError::Db(error)) => return Err(error.into()),
    }
    snapshots::insert(&mut tx, id, snapshot, now).await?;
    let row = attempts::get_owned(&mut tx, user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::CREATED,
        views::created(&row, snapshot, &token, now, &[]),
    ))
}

/// `GET /api/v1/attempts/{attempt_id}`
pub async fn get_attempt(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let now = state.clock.now();
    let (mut tx, row, _hash) = gate::locked(&state, caller.user_id, id, now).await?;
    let revealed = reveals::of_row(&mut tx, &row).await?;
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, views::status(&row, now, &revealed)).into_response())
}

/// `GET /api/v1/attempts/{attempt_id}/content`
pub async fn get_attempt_content(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let mut conn = state.pool.acquire().await?;
    let row = attempts::get_owned(&mut conn, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let snapshot = snapshots::get(&mut conn, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Reply::json(StatusCode::OK, views::content(&row, &snapshot)).into_response())
}

/// `POST /api/v1/attempts/{attempt_id}/claim`
pub async fn claim_attempt(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let bytes = read_body(request_body, SMALL_BODY_BYTES).await?;
    let path = format!("/api/v1/attempts/{id}/claim");
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: &path,
        headers: &headers,
        body: &bytes,
        replay_created_as_ok: false,
    };
    idempotent::run(&state, call, || claim(&state, caller.user_id, id, &bytes)).await
}

async fn claim(state: &AppState, user_id: Uuid, id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let map = parse_object(bytes, &["device_name"])?;
    let mut errors = Vec::new();
    let device_name = device_name_of(map.get("device_name"), "device_name", &mut errors);
    let Some(device_name) = device_name.filter(|_| errors.is_empty()) else {
        return Err(ApiError::from(Problem::validation(errors)));
    };
    let token = new_token()?;
    let now = state.clock.now();
    let (mut tx, row, _old_hash) = gate::locked(state, user_id, id, now).await?;
    if row.state().is_submitted() {
        return gate::refuse(tx, problems::already_submitted()).await;
    }
    attempts::set_lease(&mut tx, id, &lease::hash(&token), &device_name, now).await?;
    let row = clock::alive(&mut tx, row, now).await?;
    // A stored reply of an earlier create or claim holds a token that is now dead; forget it so
    // that no live or dead token lingers beyond the newest claim.
    sqlx::query(
        "DELETE FROM idempotency_keys WHERE scope = $1 AND state = 'done' \
         AND body->>'lease_token' IS NOT NULL \
         AND (body->>'id' = $2 OR path = $3)",
    )
    .bind(user_id)
    .bind(id.to_string())
    .bind(format!("/api/v1/attempts/{id}/claim"))
    .execute(&mut *tx)
    .await?;
    let responses = save::all_current(&mut tx, id).await?;
    let (items, version) = annotations::get(&mut tx, id).await?;
    let revealed = reveals::of_row(&mut tx, &row).await?;
    tx.commit().await?;
    let mut body = json!({
        "lease_token": token,
        "state": row.state,
        "server_time": views::timestamp(now),
        "version": row.version,
        "responses": responses.iter().map(views::current).collect::<Vec<_>>(),
        "annotations": {"items": items, "version": version},
    });
    if let Some(map) = body.as_object_mut() {
        if let Some(left) = views::remaining(&row, now).filter(|_| row.mode == "practice") {
            map.insert("remaining_ms".to_owned(), json!(left));
        }
        if let Some(info) = views::practice_info(&row, &revealed) {
            map.insert("practice".to_owned(), info);
        }
    }
    Ok(Reply::json(StatusCode::OK, body))
}
