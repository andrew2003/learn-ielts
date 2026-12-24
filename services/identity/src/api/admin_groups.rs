//! `/api/v1/admin/groups*`: entitlement groups.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::audit::{self, Actor, Code, Entry, Fields, Value as Kept};
use common::auth::Role;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::body::{parse_object, read_body};
use super::caller::AdminCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{self, Call, Reply};
use crate::app::AppState;
use crate::domain::groups::{Flags, Limits, MAX_GROUPS, group_name, parse_flags};
use crate::store::groups::{self, GroupRow, GroupValues};

pub const NAME_TAKEN: &str = "NAME_TAKEN";
pub const GROUP_IN_USE: &str = "GROUP_IN_USE";

fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

fn not_found() -> ApiError {
    ApiError::from(Problem::not_found())
}

fn conflict(code: &str, title: &str) -> ApiError {
    ApiError::from(Problem::new(StatusCode::CONFLICT, code, title))
}

fn group_json(row: &GroupRow) -> Value {
    json!({
        "id": row.id,
        "name": row.name,
        "limits": row.limits.0,
        "flags": row.flags.0,
        "member_count": row.member_count,
    })
}

pub async fn list(State(state): State<Arc<AppState>>, _admin: AdminCaller) -> ApiResult<Response> {
    let mut connection = state.pool.acquire().await?;
    let rows = groups::list(&mut connection, MAX_GROUPS).await?;
    let items: Vec<Value> = rows.iter().map(group_json).collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}

/// The fields a body carries; an absent one keeps its value.
struct GroupPatch {
    name: Option<String>,
    limits: Option<Limits>,
    flags: Option<Flags>,
}

fn field<T>(
    map: &Map<String, Value>,
    name: &str,
    parse: impl Fn(&Value) -> Option<T>,
) -> ApiResult<Option<T>> {
    map.get(name)
        .map(|value| parse(value).ok_or_else(|| invalid(name, "INVALID")))
        .transpose()
}

fn read_patch(bytes: &[u8]) -> ApiResult<GroupPatch> {
    let map = parse_object(bytes, &["name", "limits", "flags"])?;
    Ok(GroupPatch {
        name: field(&map, "name", |value| value.as_str().and_then(group_name))?,
        limits: field(&map, "limits", Limits::parse)?,
        flags: field(&map, "flags", parse_flags)?,
    })
}

/// What the audit log keeps of a group: its limits, the names of its switches, and its name
/// only when that is a plain identifier.
fn kept(id: Uuid, name: &str, limits: Limits, flags: &Flags) -> Fields {
    let mut fields: Fields = vec![("name", groups::audit_name(id, name))];
    for (field, limit) in [
        ("ai_jobs_per_day", limits.ai_jobs_per_day),
        (
            "speaking_minutes_per_month",
            limits.speaking_minutes_per_month,
        ),
        ("storage_mb", limits.storage_mb),
    ] {
        if let Some(limit) = limit {
            fields.push((field, Kept::Int(limit)));
        }
    }
    let switches = |wanted: bool| {
        let names = flags
            .iter()
            .filter(|(_, on)| **on == wanted)
            .filter_map(|(name, _)| Code::new(name).map(Kept::Code))
            .collect();
        Kept::List(names)
    };
    fields.push(("flags_on", switches(true)));
    fields.push(("flags_off", switches(false)));
    fields
}

async fn record(
    state: &AppState,
    transaction: &mut Transaction<'_, Postgres>,
    admin: AdminCaller,
    action: &'static str,
    group_id: Uuid,
    before: Fields,
    after: Fields,
) -> ApiResult<()> {
    let entry = Entry {
        actor: Actor::Person {
            id: admin.user_id,
            role: Role::Admin,
        },
        action,
        target_type: "group",
        target_id: Code::from(group_id),
        before,
        after,
        reason: None,
    };
    audit::record(transaction, state.ids.next_id(), state.clock.now(), &entry).await?;
    Ok(())
}

/// The unique index over the lower-cased name is the one that can be broken here.
fn name_error(error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(|error| error.is_unique_violation())
    {
        conflict(NAME_TAKEN, "Name already used.")
    } else {
        ApiError::from(error)
    }
}

async fn add_group(state: &AppState, admin: AdminCaller, bytes: &[u8]) -> ApiResult<Reply> {
    let patch = read_patch(bytes)?;
    let name = patch.name.ok_or_else(|| invalid("name", "REQUIRED"))?;
    let limits = patch.limits.unwrap_or_default();
    let flags = patch.flags.unwrap_or_default();
    let mut transaction = state.pool.begin().await?;
    groups::lock(&mut transaction).await?;
    let existing = usize::try_from(groups::count(&mut transaction).await?).unwrap_or(usize::MAX);
    if existing >= MAX_GROUPS {
        return Err(invalid("name", "TOO_MANY"));
    }
    let id = state.ids.next_id();
    let values = GroupValues {
        name: &name,
        limits,
        flags: &flags,
    };
    groups::insert(&mut transaction, id, &values, state.clock.now())
        .await
        .map_err(name_error)?;
    let after = kept(id, &name, limits, &flags);
    record(
        state,
        &mut transaction,
        admin,
        "group.create",
        id,
        Vec::new(),
        after,
    )
    .await?;
    let row = groups::get(&mut transaction, id)
        .await?
        .ok_or_else(not_found)?;
    transaction.commit().await?;
    Ok(Reply::json(StatusCode::CREATED, group_json(&row)))
}

async fn change_group(
    state: &AppState,
    admin: AdminCaller,
    id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let patch = read_patch(bytes)?;
    if patch.name.is_none() && patch.limits.is_none() && patch.flags.is_none() {
        return Err(invalid("body", "REQUIRED"));
    }
    let mut transaction = state.pool.begin().await?;
    groups::lock(&mut transaction).await?;
    let old = groups::get(&mut transaction, id)
        .await?
        .ok_or_else(not_found)?;
    let name = patch.name.unwrap_or_else(|| old.name.clone());
    let limits = patch.limits.unwrap_or(old.limits.0);
    let flags = patch.flags.unwrap_or_else(|| old.flags.0.clone());
    if (&name, limits, &flags) != (&old.name, old.limits.0, &old.flags.0) {
        let values = GroupValues {
            name: &name,
            limits,
            flags: &flags,
        };
        groups::update(&mut transaction, id, &values, state.clock.now())
            .await
            .map_err(name_error)?;
        let before = kept(id, &old.name, old.limits.0, &old.flags.0);
        let after = kept(id, &name, limits, &flags);
        record(
            state,
            &mut transaction,
            admin,
            "group.update",
            id,
            before,
            after,
        )
        .await?;
    }
    let row = groups::get(&mut transaction, id)
        .await?
        .ok_or_else(not_found)?;
    transaction.commit().await?;
    Ok(Reply::json(StatusCode::OK, group_json(&row)))
}

async fn remove_group(state: &AppState, admin: AdminCaller, id: Uuid) -> ApiResult<Reply> {
    let mut transaction = state.pool.begin().await?;
    groups::lock(&mut transaction).await?;
    let old = groups::get(&mut transaction, id)
        .await?
        .ok_or_else(not_found)?;
    if old.member_count > 0 {
        return Err(conflict(GROUP_IN_USE, "The group is in use."));
    }
    groups::delete(&mut transaction, id).await?;
    let before = kept(id, &old.name, old.limits.0, &old.flags.0);
    record(
        state,
        &mut transaction,
        admin,
        "group.delete",
        id,
        before,
        Vec::new(),
    )
    .await?;
    transaction.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    admin: AdminCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || add_group(&state, admin, &bytes)).await
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    admin: AdminCaller,
    Path(raw_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = Uuid::parse_str(&raw_id).map_err(|_| not_found())?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "PATCH",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || change_group(&state, admin, id, &bytes)).await
}

pub async fn remove(
    State(state): State<Arc<AppState>>,
    admin: AdminCaller,
    Path(raw_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = Uuid::parse_str(&raw_id).map_err(|_| not_found())?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "DELETE",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || remove_group(&state, admin, id)).await
}
