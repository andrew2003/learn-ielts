//! `/api/v1/admin/users*`: find accounts, lock them, set their roles and groups.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Extension;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::audit::{self, Actor, Code, Entry, Fields, Value as Kept};
use common::auth::Role;
use common::problem::{FieldError, Problem};
use common::trace::TraceId;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::body::{FieldReader, parse_object, query_pairs, read_body};
use super::caller::AdminCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{self, Call, Reply};
use super::views;
use crate::app::AppState;
use crate::domain::groups::MAX_GROUPS_PER_USER;
use crate::events;
use crate::store::users::{AccountRow, UserFilter};
use crate::store::{accounts, groups, users};

pub const LAST_ADMIN: &str = "LAST_ADMIN";
const DEFAULT_PAGE_SIZE: i64 = 20;
const MAX_PAGE_SIZE: i64 = 100;
const MAX_QUERY_CHARS: usize = 100;
const MAX_ROLES: usize = 3;

fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

fn not_found() -> ApiError {
    ApiError::from(Problem::not_found())
}

fn last_admin() -> ApiError {
    ApiError::from(Problem::new(
        StatusCode::CONFLICT,
        LAST_ADMIN,
        "This is the last admin.",
    ))
}

fn path_id(raw: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(raw).map_err(|_| not_found())
}

fn account_json(row: &AccountRow) -> serde_json::Map<String, Value> {
    let groups: Vec<Value> = row
        .group_ids
        .iter()
        .zip(&row.group_names)
        .zip(&row.group_expiries)
        .map(|((id, name), expires_at)| {
            json!({"group_id": id, "name": name, "expires_at": expires_at.map(views::rfc3339)})
        })
        .collect();
    let mut body = serde_json::Map::new();
    for (name, value) in [
        ("id", json!(row.id)),
        ("email", json!(row.email)),
        ("display_name", json!(row.display_name)),
        ("account_type", json!(row.account_type)),
        ("roles", json!(row.roles)),
        ("groups", json!(groups)),
        ("locked", json!(row.status == "locked")),
        ("created_at", json!(views::rfc3339(row.created_at))),
        ("last_seen_at", json!(row.last_seen_at.map(views::rfc3339))),
    ] {
        body.insert(name.to_owned(), value);
    }
    body
}

fn detail_json(row: &AccountRow) -> Value {
    let mut body = account_json(row);
    body.insert("devices".to_owned(), json!(row.devices));
    body.insert(
        "two_factor_enabled".to_owned(),
        json!(row.two_factor_enabled),
    );
    body.insert("locked_reason".to_owned(), json!(row.locked_reason));
    Value::Object(body)
}

fn read_filter(uri: &Uri) -> ApiResult<(UserFilter, i64)> {
    let mut filter = UserFilter::default();
    let mut limit = DEFAULT_PAGE_SIZE;
    for (name, value) in query_pairs(uri) {
        let bad = || invalid(&name, "INVALID");
        match name.as_str() {
            "q" => {
                if value.chars().count() > MAX_QUERY_CHARS {
                    return Err(bad());
                }
                filter.prefix = Some(value).filter(|text| !text.is_empty());
            }
            "role" => filter.role = Some(Role::parse(&value).ok_or_else(bad)?),
            "locked" => filter.locked = Some(value.parse().map_err(|_| bad())?),
            "group_id" => filter.group_id = Some(Uuid::parse_str(&value).map_err(|_| bad())?),
            "limit" => {
                limit = value
                    .parse()
                    .ok()
                    .filter(|number| (1..=MAX_PAGE_SIZE).contains(number))
                    .ok_or_else(bad)?;
            }
            "cursor" => filter.after = Some(audit::decode_cursor(&value).ok_or_else(bad)?),
            _ => {}
        }
    }
    Ok((filter, limit))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    _admin: AdminCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let (filter, limit) = read_filter(&uri)?;
    let mut connection = state.pool.acquire().await?;
    let mut rows = users::search(&mut connection, &filter, state.clock.now(), limit + 1).await?;
    let size = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = rows.len() > size;
    rows.truncate(size);
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|row| audit::encode_cursor((row.created_at, row.id)));
    let items: Vec<Value> = rows
        .iter()
        .map(|row| Value::Object(account_json(row)))
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": items, "next_cursor": next_cursor}),
    )
    .into_response())
}

pub async fn detail(
    State(state): State<Arc<AppState>>,
    _admin: AdminCaller,
    Path(raw_id): Path<String>,
) -> ApiResult<Response> {
    let id = path_id(&raw_id)?;
    let mut connection = state.pool.acquire().await?;
    let row = users::find(&mut connection, id, state.clock.now())
        .await?
        .ok_or_else(not_found)?;
    Ok(Reply::json(StatusCode::OK, detail_json(&row)).into_response())
}

/// The account as it is inside the transaction that just changed it.
async fn changed_account(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    now: OffsetDateTime,
) -> ApiResult<Reply> {
    let row = users::find(transaction, id, now)
        .await?
        .ok_or_else(not_found)?;
    Ok(Reply::json(StatusCode::OK, detail_json(&row)))
}

struct Change {
    action: &'static str,
    user_id: Uuid,
    before: Fields,
    after: Fields,
    reason: Option<String>,
}

async fn record(
    state: &AppState,
    transaction: &mut Transaction<'_, Postgres>,
    admin: AdminCaller,
    change: Change,
) -> ApiResult<()> {
    let entry = Entry {
        actor: Actor::Person {
            id: admin.user_id,
            role: Role::Admin,
        },
        action: change.action,
        target_type: "user",
        target_id: Code::from(change.user_id),
        before: change.before,
        after: change.after,
        reason: change.reason,
    };
    audit::record(transaction, state.ids.next_id(), state.clock.now(), &entry).await?;
    Ok(())
}

fn read_reason(bytes: &[u8]) -> ApiResult<String> {
    let map = parse_object(bytes, &["reason"])?;
    let mut reader = FieldReader::new();
    let reason = reader.string(&map, "reason").map(str::to_owned);
    if reason.as_deref().is_some_and(|text| {
        text.trim().is_empty() || text.chars().count() > audit::MAX_REASON_CHARS
    }) {
        reader.invalid("reason");
    }
    reader.finish()?;
    reason.ok_or_else(|| ApiError::from(Problem::internal()))
}

async fn set_locked(
    state: &AppState,
    admin: AdminCaller,
    user_id: Uuid,
    reason: String,
    trace_id: &str,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    users::lock_admins(&mut transaction).await?;
    let user = accounts::get_for_update(&mut transaction, user_id)
        .await?
        .ok_or_else(not_found)?;
    if user.status != "locked" {
        let locked = users::lock(&mut transaction, user_id, &reason, now).await?;
        if locked
            && accounts::roles_of(&mut transaction, user_id)
                .await?
                .contains(&Role::Admin)
            && users::count_active_admins(&mut transaction).await? == 0
        {
            return Err(last_admin());
        }
        let ended =
            events::sign_out_everywhere(&state.outbox, &mut transaction, user_id, now, trace_id)
                .await?;
        if locked || ended > 0 {
            let change = Change {
                action: "user.lock",
                user_id,
                before: vec![("locked", Kept::Bool(false))],
                after: vec![("locked", Kept::Bool(locked))],
                reason: Some(reason),
            };
            record(state, &mut transaction, admin, change).await?;
        }
    }
    let reply = changed_account(&mut transaction, user_id, now).await?;
    transaction.commit().await?;
    Ok(reply)
}

async fn set_unlocked(
    state: &AppState,
    admin: AdminCaller,
    user_id: Uuid,
    reason: String,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    users::lock_admins(&mut transaction).await?;
    if !users::exists(&mut transaction, user_id).await? {
        return Err(not_found());
    }
    if users::unlock(&mut transaction, user_id, now).await? {
        let change = Change {
            action: "user.unlock",
            user_id,
            before: vec![("locked", Kept::Bool(true))],
            after: vec![("locked", Kept::Bool(false))],
            reason: Some(reason),
        };
        record(state, &mut transaction, admin, change).await?;
    }
    let reply = changed_account(&mut transaction, user_id, now).await?;
    transaction.commit().await?;
    Ok(reply)
}

pub async fn lock(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    admin: AdminCaller,
    Path(raw_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    admin.require_step_up()?;
    let user_id = path_id(&raw_id)?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        let reason = read_reason(&bytes)?;
        set_locked(&state, admin, user_id, reason, &trace.0).await
    })
    .await
}

pub async fn unlock(
    State(state): State<Arc<AppState>>,
    admin: AdminCaller,
    Path(raw_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    admin.require_step_up()?;
    let user_id = path_id(&raw_id)?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        let reason = read_reason(&bytes)?;
        set_unlocked(&state, admin, user_id, reason).await
    })
    .await
}

/// One to three different roles, in the order the database gives them.
fn read_roles(bytes: &[u8]) -> ApiResult<Vec<Role>> {
    let map = parse_object(bytes, &["roles"])?;
    let listed = match map.get("roles") {
        Some(Value::Array(listed)) if (1..=MAX_ROLES).contains(&listed.len()) => listed,
        Some(_) => return Err(invalid("roles", "INVALID")),
        None => return Err(invalid("roles", "REQUIRED")),
    };
    let mut roles = listed
        .iter()
        .map(|value| value.as_str().and_then(Role::parse))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("roles", "INVALID"))?;
    roles.sort_by_key(|role| role.as_str());
    roles.dedup();
    if roles.len() == listed.len() {
        Ok(roles)
    } else {
        Err(invalid("roles", "DUPLICATE"))
    }
}

async fn replace_roles(
    state: &AppState,
    admin: AdminCaller,
    user_id: Uuid,
    roles: Vec<Role>,
    trace_id: &str,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    users::lock_admins(&mut transaction).await?;
    let user = accounts::get_for_update(&mut transaction, user_id)
        .await?
        .ok_or_else(not_found)?;
    let fits = roles
        .iter()
        .all(|role| user.is_staff() != (*role == Role::Learner));
    if !fits {
        return Err(invalid("roles", "INVALID"));
    }
    let before = accounts::roles_of(&mut transaction, user_id).await?;
    if before != roles {
        users::replace_roles(&mut transaction, user_id, &user.account_type, &roles, now).await?;
        if before.contains(&Role::Admin)
            && !roles.contains(&Role::Admin)
            && users::count_active_admins(&mut transaction).await? == 0
        {
            return Err(last_admin());
        }
        events::sign_out_everywhere(&state.outbox, &mut transaction, user_id, now, trace_id)
            .await?;
        let change = Change {
            action: "user.roles",
            user_id,
            before: accounts::roles_kept(&before),
            after: accounts::roles_kept(&roles),
            reason: None,
        };
        record(state, &mut transaction, admin, change).await?;
    }
    let reply = changed_account(&mut transaction, user_id, now).await?;
    transaction.commit().await?;
    Ok(reply)
}

pub async fn set_roles(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    admin: AdminCaller,
    Path(raw_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    admin.require_step_up()?;
    let user_id = path_id(&raw_id)?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "PUT",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        let roles = read_roles(&bytes)?;
        replace_roles(&state, admin, user_id, roles, &trace.0).await
    })
    .await
}

type Assignment = (Uuid, Option<OffsetDateTime>);

fn read_assignment(value: &Value) -> Option<Assignment> {
    let object = value.as_object()?;
    if object.len() != 2 {
        return None;
    }
    let group_id = Uuid::parse_str(object.get("group_id")?.as_str()?).ok()?;
    let expires_at = match object.get("expires_at")? {
        Value::Null => None,
        Value::String(text) => Some(OffsetDateTime::parse(text, &Rfc3339).ok()?),
        _ => return None,
    };
    Some((group_id, expires_at))
}

fn read_assignments(bytes: &[u8], now: OffsetDateTime) -> ApiResult<Vec<Assignment>> {
    let map = parse_object(bytes, &["groups"])?;
    let listed = match map.get("groups") {
        Some(Value::Array(listed)) => listed,
        Some(_) => return Err(invalid("groups", "INVALID")),
        None => return Err(invalid("groups", "REQUIRED")),
    };
    if listed.len() > MAX_GROUPS_PER_USER {
        return Err(invalid("groups", "TOO_MANY"));
    }
    let assignments = listed
        .iter()
        .map(read_assignment)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("groups", "INVALID"))?;
    let mut seen = HashSet::new();
    if !assignments.iter().all(|(id, _)| seen.insert(*id)) {
        return Err(invalid("groups", "DUPLICATE"));
    }
    if assignments
        .iter()
        .any(|(_, expires_at)| expires_at.is_some_and(|at| at <= now))
    {
        return Err(invalid("groups", "IN_PAST"));
    }
    Ok(assignments)
}

fn memberships_kept(memberships: &[groups::Membership]) -> Fields {
    let names = memberships
        .iter()
        .map(|group| groups::audit_name(group.id, &group.name))
        .collect();
    vec![("groups", Kept::List(names))]
}

async fn replace_groups(
    state: &AppState,
    admin: AdminCaller,
    user_id: Uuid,
    assignments: Vec<Assignment>,
) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    groups::lock(&mut transaction).await?;
    accounts::get_for_update(&mut transaction, user_id)
        .await?
        .ok_or_else(not_found)?;
    let ids: Vec<Uuid> = assignments.iter().map(|(id, _)| *id).collect();
    if groups::names(&mut transaction, &ids).await?.len() != ids.len() {
        return Err(invalid("groups", "UNKNOWN"));
    }
    let before = groups::of_user(&mut transaction, user_id).await?;
    groups::set_for_user(&mut transaction, user_id, &assignments).await?;
    let after = groups::of_user(&mut transaction, user_id).await?;
    if before != after {
        let change = Change {
            action: "user.groups",
            user_id,
            before: memberships_kept(&before),
            after: memberships_kept(&after),
            reason: None,
        };
        record(state, &mut transaction, admin, change).await?;
    }
    let reply = changed_account(&mut transaction, user_id, now).await?;
    transaction.commit().await?;
    Ok(reply)
}

pub async fn set_groups(
    State(state): State<Arc<AppState>>,
    admin: AdminCaller,
    Path(raw_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let user_id = path_id(&raw_id)?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: admin.user_id,
        method: "PUT",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        let assignments = read_assignments(&bytes, state.clock.now())?;
        replace_groups(&state, admin, user_id, assignments).await
    })
    .await
}
