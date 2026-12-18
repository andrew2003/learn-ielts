//! `/api/v1/me` and `/api/v1/me/devices`: the caller's own account and devices.

use std::sync::Arc;

use axum::Extension;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::auth::Role;
use common::problem::{FieldError, Problem, code};
use common::trace::TraceId;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::body::{FieldReader, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{self, Call, Reply};
use super::views;
use crate::app::AppState;
use crate::domain::profile::{Locale, display_name};
use crate::events;
use crate::store::accounts::{self, ProfileChange, UserRecord};
use crate::store::devices::{self, After};
use crate::store::prefs;
use crate::store::sessions;

pub const DEFAULT_PAGE_SIZE: i64 = 20;
pub const MAX_PAGE_SIZE: i64 = 100;
const MAX_TZ_CHARS: usize = 64;
const NANOS_PER_MICRO: i128 = 1_000;

async fn load_user(state: &AppState, caller: UserCaller) -> ApiResult<(UserRecord, Vec<Role>)> {
    let mut connection = state.pool.acquire().await?;
    let user = accounts::get(&mut connection, caller.user_id)
        .await?
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
    let roles = accounts::roles_of(&mut connection, user.id).await?;
    Ok((user, roles))
}

fn me_reply(user: &UserRecord, roles: &[Role]) -> Reply {
    Reply::json(StatusCode::OK, views::me(user, roles))
        .with_header(header::ETAG, &views::etag(user.version))
}

pub async fn get_me(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let (user, roles) = load_user(&state, caller).await?;
    Ok(me_reply(&user, &roles).into_response())
}

pub async fn update_me(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    caller: UserCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let if_match = headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let call = Call {
        scope: caller.user_id,
        method: "PATCH",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        patch_profile(&state, &trace.0, caller, if_match, &bytes)
    })
    .await
}

struct ProfilePatch {
    /// `Some(None)` clears the name.
    display_name: Option<Option<String>>,
    tz: Option<String>,
    locale: Option<Locale>,
}

fn read_patch(bytes: &[u8]) -> ApiResult<ProfilePatch> {
    let map = parse_object(bytes, &["display_name", "tz", "locale"])?;
    let mut reader = FieldReader::new();
    let display_name = match map.get("display_name") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(raw)) => match display_name(raw) {
            Ok(name) => Some(Some(name)),
            Err(error) => {
                reader.extend(vec![error]);
                None
            }
        },
        Some(_) => {
            reader.invalid("display_name");
            None
        }
    };
    let tz = match map.get("tz") {
        None => None,
        Some(Value::String(raw)) if (1..=MAX_TZ_CHARS).contains(&raw.chars().count()) => {
            Some(raw.clone())
        }
        Some(_) => {
            reader.invalid("tz");
            None
        }
    };
    let locale = match map.get("locale") {
        None => None,
        Some(Value::String(raw)) => {
            let parsed = Locale::parse(raw);
            if parsed.is_none() {
                reader.invalid("locale");
            }
            parsed
        }
        Some(_) => {
            reader.invalid("locale");
            None
        }
    };
    reader.finish()?;
    Ok(ProfilePatch {
        display_name,
        tz,
        locale,
    })
}

/// `"3"`, `W/"3"` and `3` all mean version 3. Anything else never matches.
pub(super) fn version_from_if_match(raw: &str) -> Option<i32> {
    let text = raw.trim();
    let text = text.strip_prefix("W/").unwrap_or(text);
    text.trim_matches('"').parse().ok()
}

pub(super) fn precondition_failed() -> ApiError {
    ApiError::from(Problem::new(
        StatusCode::PRECONDITION_FAILED,
        code::PRECONDITION_FAILED,
        "The user changed since the ETag.",
    ))
}

async fn patch_profile(
    state: &AppState,
    trace_id: &str,
    caller: UserCaller,
    if_match: Option<String>,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let patch = read_patch(bytes)?;
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    let user = accounts::get_for_update(&mut transaction, caller.user_id)
        .await?
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
    if let Some(raw) = if_match.as_deref()
        && version_from_if_match(raw) != Some(user.version)
    {
        return Err(precondition_failed());
    }
    if let Some(tz) = patch.tz.as_deref()
        && !accounts::timezone_exists(&mut transaction, tz).await?
    {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            "tz", "INVALID",
        )])));
    }

    let mut changed: Vec<&str> = Vec::new();
    let new_name = match patch.display_name {
        Some(name) if name != user.display_name => {
            changed.push("display_name");
            name
        }
        _ => user.display_name.clone(),
    };
    let new_tz = match patch.tz {
        Some(tz) if tz != user.tz => {
            changed.push("tz");
            tz
        }
        _ => user.tz.clone(),
    };
    let new_locale = match patch.locale {
        Some(locale) if locale.as_str() != user.locale => {
            changed.push("locale");
            locale.as_str().to_owned()
        }
        _ => user.locale.clone(),
    };
    if changed.is_empty() {
        let roles = accounts::roles_of(&mut transaction, user.id).await?;
        return Ok(me_reply(&user, &roles));
    }
    accounts::update_profile(
        &mut transaction,
        user.id,
        &ProfileChange {
            display_name: new_name.as_deref(),
            tz: &new_tz,
            locale: &new_locale,
        },
        now,
    )
    .await?;
    let version = user.version + 1;
    let event_version = prefs::version_sum(&mut transaction, user.id).await?;
    events::profile_updated(
        &state.outbox,
        &mut transaction,
        user.id,
        event_version,
        &changed,
        trace_id,
    )
    .await?;
    let roles = accounts::roles_of(&mut transaction, user.id).await?;
    transaction.commit().await?;
    let updated = UserRecord {
        display_name: new_name,
        tz: new_tz,
        locale: new_locale,
        version,
        ..user
    };
    Ok(me_reply(&updated, &roles))
}

fn bad_query(field: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, "INVALID")]))
}

pub fn encode_cursor(last_used_at: OffsetDateTime, id: Uuid) -> String {
    let micros = last_used_at.unix_timestamp_nanos() / NANOS_PER_MICRO;
    URL_SAFE_NO_PAD.encode(format!("{micros}.{id}"))
}

pub fn decode_cursor(raw: &str) -> Option<After> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (micros, id) = text.split_once('.')?;
    let micros: i128 = micros.parse().ok()?;
    let nanos = micros.checked_mul(NANOS_PER_MICRO)?;
    Some(After {
        last_used_at: OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?,
        id: Uuid::parse_str(id).ok()?,
    })
}

pub async fn list_devices(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let mut limit = DEFAULT_PAGE_SIZE;
    let mut after = None;
    for (name, value) in query_pairs(&uri) {
        match name.as_str() {
            "limit" => {
                limit = value
                    .parse()
                    .ok()
                    .filter(|number| (1..=MAX_PAGE_SIZE).contains(number))
                    .ok_or_else(|| bad_query("limit"))?;
            }
            "cursor" => after = Some(decode_cursor(&value).ok_or_else(|| bad_query("cursor"))?),
            _ => {}
        }
    }
    let now = state.clock.now();
    let mut connection = state.pool.acquire().await?;
    let mut rows =
        devices::list_live(&mut connection, caller.user_id, now, limit + 1, after).await?;
    let page_size = usize::try_from(limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > page_size;
    rows.truncate(page_size);
    let next_cursor = if has_more {
        rows.last()
            .map(|row| encode_cursor(row.last_used_at, row.id))
    } else {
        None
    };
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "name": row.name,
                "platform": row.platform,
                "app_version": row.app_version,
                "last_used_at": views::rfc3339(row.last_used_at),
                "created_at": views::rfc3339(row.created_at),
                "current": row.id == caller.device_id,
            })
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}),
    )
    .into_response())
}

/// Signs a device of the caller out. Not the caller's, or already out: `404`, the same for both.
pub async fn revoke_device(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    caller: UserCaller,
    Path(device_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let call = Call {
        scope: caller.user_id,
        method: "DELETE",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        sign_device_out(&state, &trace.0, caller, &device_id)
    })
    .await
}

async fn sign_device_out(
    state: &AppState,
    trace_id: &str,
    caller: UserCaller,
    raw_device_id: &str,
) -> ApiResult<Reply> {
    let device_id = Uuid::parse_str(raw_device_id)
        .map_err(|_| ApiError::from(Problem::bad_request("The device id is not a UUID.")))?;
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    let Some(session_id) =
        sessions::revoke_device(&mut transaction, caller.user_id, device_id, now).await?
    else {
        return Err(ApiError::from(Problem::not_found()));
    };
    events::session_revoked(
        &state.outbox,
        &mut transaction,
        caller.user_id,
        session_id,
        device_id,
        trace_id,
    )
    .await?;
    transaction.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn if_match_forms() {
        assert_eq!(version_from_if_match("\"3\""), Some(3));
        assert_eq!(version_from_if_match("W/\"3\""), Some(3));
        assert_eq!(version_from_if_match(" 3 "), Some(3));
        for bad in ["", "\"x\"", "*", "\"3\", \"4\""] {
            assert_eq!(version_from_if_match(bad), None, "{bad}");
        }
    }

    #[test]
    fn cursor_round_trips_and_refuses_tampering() {
        let at = OffsetDateTime::from_unix_timestamp_nanos(1_800_000_000_123_456_000).unwrap();
        let id = Uuid::from_u128(77);
        let encoded = encode_cursor(at, id);
        let decoded = decode_cursor(&encoded).unwrap();
        assert_eq!(decoded.last_used_at, at);
        assert_eq!(decoded.id, id);
        let short = &encoded[..encoded.len() - 3];
        let bad_id = URL_SAFE_NO_PAD.encode("1.not-a-uuid");
        for bad in ["", "!!!", "YWJj", short, bad_id.as_str()] {
            assert!(decode_cursor(bad).is_none(), "{bad}");
        }
    }
}
