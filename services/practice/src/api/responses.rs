//! Saving answer operations, with the lease (one tab) or without it (sync).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::body::{
    OPS_BODY_BYTES, SYNC_BODY_BYTES, lease_token, parse_id, parse_object, read_body,
};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Reply, require_key};
use super::views;
use crate::app::AppState;
use crate::domain::lease;
use crate::domain::ops::{self, MAX_OPS_SAVE, MAX_OPS_SYNC, MAX_SYNC_ITEMS, Op};
use crate::store::save::SaveOutcome;
use crate::store::{attempts, save, snapshots};

/// The question ids of the attempt with their kind.
async fn question_types(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> ApiResult<BTreeMap<Uuid, String>> {
    let snapshot = snapshots::get(conn, attempt_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(snapshot
        .questions
        .into_iter()
        .map(|question| (question.id, question.question_type))
        .collect())
}

fn outcome_body(outcome: &SaveOutcome) -> Value {
    json!({
        "applied": outcome.applied,
        "rejected": outcome.rejected.iter().map(views::rejected).collect::<Vec<_>>(),
        "version": outcome.version,
    })
}

/// `PATCH /api/v1/attempts/{attempt_id}/responses`
pub async fn save_responses(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    require_key(&headers)?;
    attempts::get_owned(&mut *state.pool.acquire().await?, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let bytes = read_body(request_body, OPS_BODY_BYTES).await?;
    let map = parse_object(&bytes, &["lease_token", "ops"])?;
    let token = lease_token(&map)?;
    let ops = ops::parse_ops("ops", map.get("ops"), MAX_OPS_SAVE)
        .map_err(|errors| ApiError::from(Problem::validation(errors)))?;
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let (row, hash) = attempts::lock_owned(&mut tx, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if row.state().is_submitted() {
        save::store_aside(&mut tx, id, &ops, now).await?;
        tx.commit().await?;
        return Err(problems::already_submitted());
    }
    if !lease::matches(token, &hash) {
        return Err(problems::lease_lost());
    }
    let types = question_types(&mut tx, id).await?;
    let outcome = save::apply_ops(&mut tx, id, &types, &ops, now).await?;
    attempts::touch_lease(&mut tx, id, now).await?;
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, outcome_body(&outcome)).into_response())
}

struct SyncItem {
    attempt_id: Uuid,
    ops: Vec<Op>,
}

fn parse_sync(bytes: &[u8]) -> ApiResult<Vec<SyncItem>> {
    let map = parse_object(bytes, &["items"])?;
    let Some(Value::Array(raw)) = map.get("items") else {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            "items", "INVALID",
        )])));
    };
    if raw.is_empty() || raw.len() > MAX_SYNC_ITEMS {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            "items", "INVALID",
        )])));
    }
    let mut items = Vec::with_capacity(raw.len());
    let mut errors = Vec::new();
    for (index, item) in raw.iter().enumerate() {
        let place = format!("items[{index}]");
        let Value::Object(fields) = item else {
            errors.push(FieldError::new(&place, "INVALID"));
            continue;
        };
        for key in fields
            .keys()
            .filter(|key| !["attempt_id", "ops"].contains(&key.as_str()))
        {
            errors.push(FieldError::new(&format!("{place}.{key}"), "UNKNOWN_FIELD"));
        }
        let attempt_id = fields
            .get("attempt_id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok());
        if attempt_id.is_none() {
            errors.push(FieldError::new(&format!("{place}.attempt_id"), "INVALID"));
        }
        match ops::parse_ops(&format!("{place}.ops"), fields.get("ops"), MAX_OPS_SYNC) {
            Ok(ops) => {
                if let Some(attempt_id) = attempt_id {
                    items.push(SyncItem { attempt_id, ops });
                }
            }
            Err(found) => errors.extend(found),
        }
    }
    if errors.is_empty() {
        Ok(items)
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

/// `POST /api/v1/sync/attempts`
pub async fn sync_attempts(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let bytes = read_body(request_body, SYNC_BODY_BYTES).await?;
    let items = parse_sync(&bytes)?;
    let mut results = Vec::with_capacity(items.len());
    for item in &items {
        results.push(sync_item(&state, caller.user_id, item).await?);
    }
    Ok(Reply::json(StatusCode::OK, json!({"items": results})).into_response())
}

/// One item in its own transaction: no lease, the same merge rules.
async fn sync_item(state: &AppState, user_id: Uuid, item: &SyncItem) -> ApiResult<Value> {
    let id = item.attempt_id;
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some((row, _hash)) = attempts::lock_owned(&mut tx, user_id, id).await? else {
        return Ok(json!({"attempt_id": id, "status": "not_found", "applied": [], "rejected": []}));
    };
    if row.state().is_submitted() {
        save::store_aside(&mut tx, id, &item.ops, now).await?;
        tx.commit().await?;
        return Ok(json!({
            "attempt_id": id,
            "status": "already_submitted",
            "applied": [],
            "rejected": [],
        }));
    }
    let types = question_types(&mut tx, id).await?;
    let outcome = save::apply_ops(&mut tx, id, &types, &item.ops, now).await?;
    tx.commit().await?;
    let mut body = outcome_body(&outcome);
    if let Some(map) = body.as_object_mut() {
        map.insert("attempt_id".to_owned(), json!(id));
        map.insert("status".to_owned(), json!("ok"));
    }
    Ok(body)
}
