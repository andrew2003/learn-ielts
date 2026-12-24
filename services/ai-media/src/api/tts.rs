//! `POST /internal/v1/tts` and `GET /api/v1/voices`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use common::problem::{FieldError, Problem};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::caller::{ServiceCaller, UserCaller};
use super::error::{ApiError, ApiResult, problems};
use super::jobs::{REQUESTERS, idempotency_key, read_body};
use crate::app::AppState;
use crate::domain::kinds::Priority;
use crate::domain::profile::TTS_TASK;
use crate::domain::tts::{
    KIND, Owner, TextProblem, Unit, dedupe_key, normalise, resolve_voice, resource_id, text_sha256,
};
use crate::domain::voices::{MAX_VOICE_ID_CHARS, voices_of};
use crate::store::assign::assign;
use crate::store::jobs::{self, Created, NewJob, Shadow};
use crate::store::tts as audio_store;

/// The accents a caller may ask for by name, without knowing the voices.
const REQUESTABLE_ACCENTS: [&str; 3] = ["british", "american", "australian"];
const FIELDS: [&str; 7] = [
    "unit", "text", "voice_id", "accent", "owner", "user_id", "priority",
];

struct Parsed {
    unit: Unit,
    text: String,
    voice_id: Option<String>,
    accent: Option<String>,
    owner: Owner,
    priority: Priority,
}

fn field_errors(errors: Vec<FieldError>) -> ApiError {
    ApiError::from(Problem::validation(errors))
}

fn string_of<'a>(map: &'a Map<String, Value>, name: &str) -> Option<Option<&'a str>> {
    match map.get(name) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.as_str())),
        Some(_) => None,
    }
}

fn parse_request(bytes: &[u8]) -> ApiResult<Parsed> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ApiError::from(Problem::bad_request("The body is not valid JSON.")))?;
    let Value::Object(map) = value else {
        return Err(field_errors(vec![FieldError::new("body", "INVALID")]));
    };
    let mut errors: Vec<FieldError> = map
        .keys()
        .filter(|key| !FIELDS.contains(&key.as_str()))
        .map(|key| FieldError::new(key, "UNKNOWN_FIELD"))
        .collect();

    let unit = match string_of(&map, "unit") {
        Some(Some(text)) => Unit::parse(text),
        _ => None,
    };
    if unit.is_none() {
        errors.push(FieldError::new("unit", "UNIT_INVALID"));
    }
    let raw_text = string_of(&map, "text").flatten();
    let text = match (unit, raw_text) {
        (Some(unit), Some(raw)) => match normalise(unit, raw) {
            Ok(text) => Some(text),
            Err(problem) => {
                errors.push(FieldError::new("text", problem.code()));
                None
            }
        },
        (_, None) => {
            errors.push(FieldError::new(
                "text",
                if map.contains_key("text") && !map.get("text").is_some_and(Value::is_null) {
                    TextProblem::Invalid.code()
                } else {
                    "REQUIRED"
                },
            ));
            None
        }
        (None, Some(_)) => None,
    };
    let voice_id = match string_of(&map, "voice_id") {
        Some(None) => None,
        Some(Some(id)) if (1..=MAX_VOICE_ID_CHARS).contains(&id.chars().count()) => {
            Some(id.to_owned())
        }
        _ => {
            errors.push(FieldError::new("voice_id", "INVALID"));
            None
        }
    };
    let accent = match string_of(&map, "accent") {
        Some(None) => None,
        Some(Some(accent)) if REQUESTABLE_ACCENTS.contains(&accent) && voice_id.is_none() => {
            Some(accent.to_owned())
        }
        _ => {
            errors.push(FieldError::new("accent", "INVALID"));
            None
        }
    };
    let user_id = match string_of(&map, "user_id") {
        Some(None) => None,
        Some(Some(text)) => match Uuid::parse_str(text) {
            Ok(id) => Some(id),
            Err(_) => {
                errors.push(FieldError::new("user_id", "INVALID"));
                None
            }
        },
        None => {
            errors.push(FieldError::new("user_id", "INVALID"));
            None
        }
    };
    let owner = match (string_of(&map, "owner"), user_id) {
        (Some(None | Some("user")), Some(id)) => Some(Owner::User(id)),
        (Some(None | Some("user")), None) => {
            if !errors.iter().any(|e| e.field == "user_id") {
                errors.push(FieldError::new("user_id", "REQUIRED"));
            }
            None
        }
        (Some(Some("system")), None) => Some(Owner::System),
        (Some(Some("system")), Some(_)) => {
            errors.push(FieldError::new("user_id", "NOT_ALLOWED"));
            None
        }
        _ => {
            errors.push(FieldError::new("owner", "INVALID"));
            None
        }
    };
    let priority = match string_of(&map, "priority") {
        Some(None) => Some(Priority::Now),
        Some(Some(text)) => Priority::parse(text).filter(|p| *p != Priority::Night),
        None => None,
    };
    if priority.is_none() {
        errors.push(FieldError::new("priority", "INVALID"));
    }
    match (unit, text, owner, priority, errors.is_empty()) {
        (Some(unit), Some(text), Some(owner), Some(priority), true) => Ok(Parsed {
            unit,
            text,
            voice_id,
            accent,
            owner,
            priority,
        }),
        _ => Err(field_errors(errors)),
    }
}

/// `POST /internal/v1/tts`.
pub async fn synthesize_speech(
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
    let request = parse_request(&bytes)?;
    let assigned = assign(&state.pool, TTS_TASK, request.owner.user_id())
        .await?
        .ok_or_else(problems::no_profile)?;
    let profile = assigned.profile;
    let (voices, default_voice) =
        voices_of(&profile.params).ok_or_else(|| ApiError::from(Problem::unavailable()))?;
    let known = |id: &str| voices.iter().any(|voice| voice.id == id);
    let asked = match &request.accent {
        None => request.voice_id.clone(),
        Some(accent) => Some(
            voices
                .iter()
                .find(|voice| &voice.accent == accent)
                .map(|voice| voice.id.clone())
                .ok_or_else(|| field_errors(vec![FieldError::new("accent", "NO_VOICE")]))?,
        ),
    };
    let requested = asked.clone().unwrap_or_else(|| default_voice.clone());
    let voice = resolve_voice(asked.as_deref(), known, &default_voice).to_owned();
    let sha = text_sha256(&request.text);

    if let Some(row) = audio_store::find(&state.pool, request.owner, &voice, &sha).await? {
        return Ok(Json(row.view(&requested).to_json()).into_response());
    }

    let mut input = json!({
        "unit": request.unit.as_str(),
        "text": request.text,
        "owner": request.owner.as_str(),
    });
    if let Some(id) = &asked {
        input["voice_id"] = json!(id);
    }
    if let Some(user) = request.owner.user_id() {
        input["user_id"] = json!(user);
    }
    let new = NewJob {
        id: state.ids.next_id(),
        kind: KIND.to_owned(),
        priority: request.priority,
        requested_by: caller.service,
        user_id: request.owner.user_id(),
        resource_type: "tts".to_owned(),
        resource_id: resource_id(request.owner, &voice, &sha),
        dedupe_key: Some(dedupe_key(request.owner, &voice, &sha)),
        idempotency_key: key,
        request_hash: Sha256::digest(&bytes).to_vec(),
        input,
        profile: Some(profile),
        fallback: assigned.fallback,
        shadow: assigned.shadow.map(|profile| Shadow {
            id: state.ids.next_id(),
            profile,
        }),
        trace_id: common::trace::current(),
        now: state.clock.now(),
    };
    let head = match jobs::create(&state.pool, &new).await? {
        Created::New(head) => {
            state.wake.notify_one();
            head
        }
        Created::Existing(head) => head,
        Created::Mismatch => return Err(problems::key_reused()),
    };
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"job_id": head.id, "state": head.state})),
    )
        .into_response())
}

/// Links of at most this many ids in one call.
const MAX_LINKS: usize = 100;
/// How long a link of speech works.
const AUDIO_LINK_TTL: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinksRequest {
    user_id: Uuid,
    audio_ids: Vec<Uuid>,
}

/// `POST /internal/v1/tts/links`. An id the user may not hear is left out, the same as one that
/// does not exist. The links are never logged.
pub async fn link_speech(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    if caller.service != "learning" {
        return Err(ApiError::forbidden());
    }
    idempotency_key(&headers)?;
    let bytes = read_body(body).await?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::from(Problem::bad_request("The body is not valid JSON.")))?;
    let request = serde_json::from_value::<LinksRequest>(value)
        .ok()
        .filter(|request| (1..=MAX_LINKS).contains(&request.audio_ids.len()))
        .ok_or_else(|| field_errors(vec![FieldError::new("body", "INVALID")]))?;
    let unavailable = || ApiError::from(Problem::unavailable());
    let store = state.store.as_ref().ok_or_else(unavailable)?;
    let keys: HashMap<Uuid, String> =
        audio_store::keys_for(&state.pool, request.user_id, &request.audio_ids)
            .await?
            .into_iter()
            .collect();
    let expires_at = (state.clock.now() + AUDIO_LINK_TTL)
        .format(&Rfc3339)
        .map_err(|_| ApiError::from(Problem::internal()))?;
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for id in &request.audio_ids {
        let Some(key) = keys.get(id).filter(|_| seen.insert(*id)) else {
            continue;
        };
        let url = store
            .presign_get(key, AUDIO_LINK_TTL)
            .await
            .map_err(|_| unavailable())?;
        items.push(json!({"audio_id": id, "url": url, "expires_at": expires_at}));
    }
    Ok(Json(json!({"items": items})).into_response())
}

/// `GET /api/v1/voices`.
pub async fn list_voices(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let profile = assign(&state.pool, TTS_TASK, Some(caller.user_id))
        .await?
        .ok_or_else(|| ApiError::from(Problem::unavailable()))?
        .profile;
    let (voices, _) =
        voices_of(&profile.params).ok_or_else(|| ApiError::from(Problem::unavailable()))?;
    Ok(Json(json!({"items": voices})).into_response())
}
