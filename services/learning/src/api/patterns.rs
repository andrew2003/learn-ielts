//! Error patterns and the edit of one error (F09-R01 to F09-R07): the list, one pattern with its
//! errors, "fixed" and "reopen" by the learner, and `PATCH` of the cause or code of one error.
//! Every query carries the caller's `user_id`; a record of someone else is a `404`.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use common::taxonomy::{Cause, ErrorCode, Skill};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use crate::app::AppState;
use crate::errors::view::{InstanceView, instance_json};
use crate::patterns::{self, InstanceCursor, Position, Scored, Tab};
use crate::store::error_instances;
use crate::store::patterns as store;

const MAX_LIMIT: usize = 100;
/// The window of the mean band that names the weakest skill.
const BAND_DAYS: i64 = 90;

struct ListQuery {
    tab: Tab,
    skill: Option<String>,
    limit: usize,
    cursor: Option<String>,
}

fn invalid(field: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, "INVALID")]))
}

fn limit_param(value: &str) -> ApiResult<usize> {
    value
        .parse::<usize>()
        .ok()
        .filter(|limit| (1..=MAX_LIMIT).contains(limit))
        .ok_or_else(|| invalid("limit"))
}

fn list_query(uri: &Uri) -> ApiResult<ListQuery> {
    let mut query = ListQuery {
        tab: Tab::ToFix,
        skill: None,
        limit: 0,
        cursor: None,
    };
    let mut limit = None;
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "tab" => query.tab = Tab::parse(&value).ok_or_else(|| invalid("tab"))?,
            "skill" => {
                let skill = Skill::parse(&value).ok_or_else(|| invalid("skill"))?;
                query.skill = Some(skill.as_str().to_owned());
            }
            "limit" => limit = Some(limit_param(&value)?),
            "cursor" => query.cursor = Some(value),
            _ => {}
        }
    }
    query.limit = limit.unwrap_or_else(|| query.tab.default_limit());
    Ok(query)
}

fn bad_cursor() -> ApiError {
    ApiError::from(Problem::bad_request("The cursor is not valid."))
}

/// Every pattern of the learner, scored.
async fn scored_patterns(state: &AppState, user_id: Uuid) -> ApiResult<Vec<Scored>> {
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let facts = store::facts(&mut conn, user_id, now)
        .await
        .map_err(store_error)?;
    let facts = store::with_rights(&mut conn, user_id, facts)
        .await
        .map_err(store_error)?;
    let means = store::band_means(&mut conn, user_id, now - Duration::days(BAND_DAYS))
        .await
        .map_err(store_error)?;
    drop(conn);
    let weakest = patterns::weakest_skill(&means);
    Ok(facts
        .into_iter()
        .map(|facts| patterns::score(facts, now, weakest))
        .collect())
}

/// `GET /api/v1/error-patterns`.
pub async fn list(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let query = list_query(&uri)?;
    let after = match &query.cursor {
        Some(text) => Some(Position::decode(text).ok_or_else(bad_cursor)?),
        None => None,
    };
    let all = scored_patterns(&state, caller.user_id).await?;
    let page = patterns::page(query.tab, query.skill.as_deref(), all, after, query.limit);
    let items: Vec<Value> = page.items.iter().map(patterns::summary_json).collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({
            "items": items,
            "next_cursor": page.next.map(Position::encode),
            "has_more": page.next.is_some(),
        }),
    )
    .into_response())
}

/// Whether an exam is open on each section; one question per section.
async fn locks_for(state: &AppState, user_id: Uuid, views: &[InstanceView]) -> HashMap<Uuid, bool> {
    let mut locks = HashMap::new();
    for view in views {
        if let Entry::Vacant(slot) = locks.entry(view.section_id) {
            slot.insert(state.lock.locked(user_id, view.section_id).await);
        }
    }
    locks
}

/// `GET /api/v1/error-patterns/{pattern_id}`.
pub async fn detail(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(pattern_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let pattern_id = parse_id(&pattern_id)?;
    let mut limit = 20;
    let mut cursor = None;
    for (name, value) in query_pairs(&uri) {
        match name.as_str() {
            "limit" => limit = limit_param(&value)?,
            "cursor" => cursor = Some(value),
            _ => {}
        }
    }
    let after = match &cursor {
        Some(text) => Some(InstanceCursor::decode(text).ok_or_else(bad_cursor)?),
        None => None,
    };
    let scored = scored_patterns(&state, caller.user_id)
        .await?
        .into_iter()
        .find(|scored| scored.facts.id == pattern_id)
        .ok_or_else(ApiError::not_found)?;
    let body = detail_json(&state, caller.user_id, &scored, after, limit).await?;
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// The `ErrorPatternDetail` of one pattern of the learner: `limit` errors from `after`.
async fn detail_json(
    state: &AppState,
    user_id: Uuid,
    scored: &Scored,
    after: Option<InstanceCursor>,
    limit: usize,
) -> ApiResult<Value> {
    let pattern_id = scored.facts.id;
    let mut conn = state.pool.acquire().await?;
    let mut views = store::instances(
        &mut conn,
        user_id,
        pattern_id,
        after.map(|cursor| (cursor.at, cursor.id)),
        i64::try_from(limit + 1).unwrap_or(i64::MAX),
    )
    .await
    .map_err(store_error)?;
    drop(conn);
    let more = views.len() > limit;
    views.truncate(limit);
    let next = if more {
        views.last().map(|view| InstanceCursor {
            at: view.occurred_at,
            id: view.id,
        })
    } else {
        None
    };
    let locks = locks_for(state, user_id, &views).await;
    let items: Vec<Value> = views
        .iter()
        .map(|view| instance_json(view, locks.get(&view.section_id).copied().unwrap_or(false)))
        .collect();
    Ok(json!({
        "pattern": patterns::summary_json(scored),
        "items": items,
        "next_cursor": next.map(InstanceCursor::encode),
        "has_more": more,
    }))
}

/// The details of the learner's open patterns that matter most, at most `count`, each with its
/// newest errors.
pub(super) async fn open_details(
    state: &AppState,
    user_id: Uuid,
    count: usize,
) -> ApiResult<Vec<Value>> {
    let all = scored_patterns(state, user_id).await?;
    let page = patterns::page(Tab::ToFix, None, all, None, count);
    let mut details = Vec::with_capacity(page.items.len());
    for scored in &page.items {
        let limit = Tab::All.default_limit();
        details.push(detail_json(state, user_id, scored, None, limit).await?);
    }
    Ok(details)
}

fn invalid_status_change(detail: &str) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "INVALID_STATUS_CHANGE",
        "Invalid status change",
    )
    .with_detail(detail)
}

/// `POST /api/v1/error-patterns/{pattern_id}/status`.
pub async fn set_status(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path(pattern_id): Path<String>,
    request_body: Body,
) -> ApiResult<Response> {
    super::reply::require_key(&headers)?;
    let pattern_id = parse_id(&pattern_id)?;
    let bytes = read_body(request_body).await?;
    let map = parse_object(&bytes, &["status"])?;
    let mut reader = FieldReader::new();
    let wanted = reader.string(&map, "status").and_then(|text| {
        let known = matches!(text, "fixed" | "reopen");
        if !known {
            reader.invalid("status");
        }
        known.then(|| text.to_owned())
    });
    reader.finish()?;
    let wanted = wanted.ok_or_else(|| invalid("status"))?;
    let path = format!("/api/v1/error-patterns/{pattern_id}/status");
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: &path,
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        change_status(&state, caller.user_id, pattern_id, wanted)
    })
    .await
}

async fn change_status(
    state: &AppState,
    user_id: Uuid,
    pattern_id: Uuid,
    wanted: String,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let current = store::lock_status(&mut tx, user_id, pattern_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    match (wanted.as_str(), current.as_str()) {
        ("fixed", "fixed") => return Err(invalid_status_change("The pattern is already fixed.")),
        ("fixed", _) => store::mark_fixed(&mut tx, user_id, pattern_id, now)
            .await
            .map_err(store_error)?,
        ("reopen", "fixed") => store::reopen(&mut tx, user_id, pattern_id, now)
            .await
            .map_err(store_error)?,
        _ => return Err(invalid_status_change("The pattern is not fixed.")),
    }
    tx.commit().await?;
    let scored = scored_patterns(state, user_id)
        .await?
        .into_iter()
        .find(|scored| scored.facts.id == pattern_id)
        .ok_or_else(ApiError::not_found)?;
    Ok(Reply::json(StatusCode::OK, patterns::summary_json(&scored)))
}

struct Edit {
    cause: Option<Cause>,
    code: Option<ErrorCode>,
}

fn parse_edit(bytes: &[u8], skill: Skill) -> ApiResult<Edit> {
    let map = parse_object(bytes, &["cause", "code"])?;
    if map.is_empty() {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            "body", "REQUIRED",
        )])));
    }
    let mut errors = Vec::new();
    let cause = match map.get("cause") {
        None => None,
        Some(Value::String(text)) => {
            let parsed = Cause::parse(text).filter(|cause| Cause::for_skill(skill).contains(cause));
            if parsed.is_none() {
                errors.push(FieldError::new("cause", "INVALID_CAUSE"));
            }
            parsed
        }
        Some(_) => {
            errors.push(FieldError::new("cause", "INVALID"));
            None
        }
    };
    let code = match map.get("code") {
        None => None,
        Some(Value::String(text)) => {
            let parsed = ErrorCode::parse(text);
            if parsed.is_none() {
                errors.push(FieldError::new("code", "INVALID_CODE"));
            }
            parsed
        }
        Some(_) => {
            errors.push(FieldError::new("code", "INVALID"));
            None
        }
    };
    if errors.is_empty() {
        Ok(Edit { cause, code })
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

/// `PATCH /api/v1/errors/{error_id}`.
pub async fn update_error(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path(error_id): Path<String>,
    request_body: Body,
) -> ApiResult<Response> {
    super::reply::require_key(&headers)?;
    let error_id = parse_id(&error_id)?;
    let bytes = read_body(request_body).await?;
    let path = format!("/api/v1/errors/{error_id}");
    let call = Call {
        scope: caller.user_id,
        method: "PATCH",
        path: &path,
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        edit_error(&state, caller.user_id, error_id, &bytes)
    })
    .await
}

async fn edit_error(
    state: &AppState,
    user_id: Uuid,
    error_id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let before = error_instances::view_of(&mut tx, user_id, error_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let skill = Skill::parse(&before.skill).ok_or_else(|| ApiError::from(Problem::internal()))?;
    let edit = parse_edit(bytes, skill)?;
    if let Some(cause) = edit.cause {
        error_instances::set_user_cause(&mut tx, user_id, error_id, None, cause.as_str(), now)
            .await
            .map_err(store_error)?;
    }
    if let Some(code) = edit.code {
        error_instances::set_user_code(&mut tx, user_id, error_id, &code.to_string(), now)
            .await
            .map_err(store_error)?;
    }
    if let (Some(cause), Some(_)) = (edit.cause, before.pattern_id) {
        let code = before
            .question_type
            .as_deref()
            .map_or_else(|| "OTHER".to_owned(), str::to_ascii_uppercase);
        let key = crate::store::patterns::PatternKey {
            user_id,
            skill: &before.skill,
            code: &code,
            cause: cause.as_str(),
        };
        store::move_error(
            &mut tx,
            &store::Move {
                instance_id: error_id,
                key,
                new_id: state.ids.next_id(),
                occurred_at: before.occurred_at,
                old_pattern: before.pattern_id,
                now,
            },
        )
        .await
        .map_err(store_error)?;
        store::progress(&mut tx, user_id, &before.skill, &code, now)
            .await
            .map_err(store_error)?;
    }
    let after = error_instances::view_of(&mut tx, user_id, error_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    let locked = state.lock.locked(user_id, after.section_id).await;
    Ok(Reply::json(StatusCode::OK, instance_json(&after, locked)))
}
