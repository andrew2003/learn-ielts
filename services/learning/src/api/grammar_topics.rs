//! The topic map of the learner, its order and the search (F08-R02): `listGrammarTopics`,
//! `setGrammarOrder`, `searchGrammar`. Every query carries the caller's `user_id`.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::UtcOffset;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::body::{parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::reply::Reply;
use crate::app::AppState;
use crate::grammar::order::{self, MAX_CUSTOM, Mode, Slot};
use crate::grammar::search::{self, MAX_QUERY_CHARS, Searchable};
use crate::identity::profile::{self, LearnerProfile};
use crate::store::grammar::{self, MapEntry};
use crate::store::grammar_errors::{self, REPEAT_DAYS, Repeated};
use crate::store::grammar_order::{self, Stored};

/// The map as one learner sees it: in their order, with the errors that decide it.
pub(super) struct Layout {
    pub mode: Mode,
    /// Every topic, in the order of the learner.
    pub topics: Vec<MapEntry>,
    pub repeated: Vec<Repeated>,
    pub profile: LearnerProfile,
}

pub(super) fn rfc3339(at: OffsetDateTime) -> ApiResult<String> {
    at.to_offset(UtcOffset::UTC)
        .format(&Rfc3339)
        .map_err(|_| ApiError::from(Problem::internal()))
}

pub(super) fn title_json(topic: &MapEntry) -> Value {
    json!({"vi": topic.title_vi, "en": topic.title_en})
}

/// The map in the order of the learner. The errors are counted when something needs them:
/// `want_repeated`, or the order `errors_first`.
pub(super) async fn layout(
    state: &AppState,
    user_id: Uuid,
    now: OffsetDateTime,
    want_repeated: bool,
    force_mode: Option<&Stored>,
) -> ApiResult<Layout> {
    let profile = profile::for_user(state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let map = grammar::topic_map(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let stored = match force_mode {
        Some(stored) => Some(stored.clone()),
        None => grammar_order::find(&mut conn, user_id)
            .await
            .map_err(store_error)?,
    };
    let (mode, custom) = stored.map_or((Mode::Map, Vec::new()), |s| (s.mode, s.topic_codes));
    let repeated = if want_repeated || mode == Mode::ErrorsFirst {
        let counts =
            grammar_errors::error_counts(&mut conn, user_id, &profile.tz, now, REPEAT_DAYS)
                .await
                .map_err(store_error)?;
        grammar_errors::repeated(&counts)
    } else {
        Vec::new()
    };
    drop(conn);
    let slots: Vec<Slot<'_>> = map
        .iter()
        .map(|topic| Slot {
            code: &topic.code,
            error_codes: &topic.error_codes,
        })
        .collect();
    let codes: Vec<String> = repeated.iter().map(|r| r.code.clone()).collect();
    let wanted = order::ordered(mode, &slots, &codes, &custom);
    let mut topics: Vec<MapEntry> = Vec::with_capacity(map.len());
    for code in &wanted {
        if let Some(topic) = map.iter().find(|topic| &topic.code == code) {
            topics.push(topic.clone());
        }
    }
    Ok(Layout {
        mode,
        topics,
        repeated,
        profile,
    })
}

/// `GET /api/v1/grammar/topics`.
pub async fn list(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let now = now_of(&state);
    let found = layout(&state, caller.user_id, now, false, None).await?;
    let mut items = Vec::with_capacity(found.topics.len());
    for topic in &found.topics {
        items.push(json!({
            "code": topic.code,
            "level": topic.level,
            "title": title_json(topic),
            "error_codes": topic.error_codes,
            "prerequisites": topic.prerequisites,
            "available": topic.available,
            "mastery": topic.mastery.map_or("not_started", |level| level.as_str()),
            "next_review_at": match topic.next_review_at {
                Some(at) => Value::String(rfc3339(at)?),
                None => Value::Null,
            },
        }));
    }
    let body = json!({"order_mode": found.mode.as_str(), "items": items});
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

// ---------------------------------------------------------------------------------------------
// Order.

struct Request {
    mode: Mode,
    custom: Vec<String>,
}

fn order_request(bytes: &[u8], known: &[String]) -> ApiResult<Request> {
    let map = parse_object(bytes, &["mode", "topic_codes"])?;
    let mode = match map.get("mode") {
        None => return Err(refused("mode", "REQUIRED")),
        Some(Value::String(text)) => Mode::parse(text),
        Some(_) => None,
    }
    .ok_or_else(|| refused("mode", "INVALID"))?;
    if mode != Mode::Custom {
        return Ok(Request {
            mode,
            custom: Vec::new(),
        });
    }
    let list = match map.get("topic_codes") {
        None | Some(Value::Null) => return Err(refused("topic_codes", "REQUIRED")),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(refused("topic_codes", "INVALID")),
    };
    if list.is_empty() {
        return Err(refused("topic_codes", "REQUIRED"));
    }
    if list.len() > MAX_CUSTOM {
        return Err(refused("topic_codes", "INVALID"));
    }
    let mut custom: Vec<String> = Vec::with_capacity(list.len());
    let mut errors: Vec<FieldError> = Vec::new();
    for item in list {
        let Some(code) = item.as_str() else {
            errors.push(FieldError::new("topic_codes", "INVALID"));
            break;
        };
        if !known.iter().any(|own| own == code) {
            errors.push(FieldError::new("topic_codes", "UNKNOWN_TOPIC"));
            break;
        }
        if custom.iter().any(|own| own == code) {
            errors.push(FieldError::new("topic_codes", "DUPLICATE"));
            break;
        }
        custom.push(code.to_owned());
    }
    if errors.is_empty() {
        Ok(Request { mode, custom })
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

async fn set_order(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let now = now_of(state);
    let known: Vec<String> = {
        let mut conn = state.pool.acquire().await?;
        grammar::topic_map(&mut conn, user_id)
            .await
            .map_err(store_error)?
            .into_iter()
            .map(|topic| topic.code)
            .collect()
    };
    let request = order_request(bytes, &known)?;
    let stored = Stored {
        mode: request.mode,
        topic_codes: request.custom,
    };
    {
        let mut conn = state.pool.acquire().await?;
        grammar_order::save(&mut conn, user_id, &stored, now)
            .await
            .map_err(store_error)?;
    }
    let found = layout(state, user_id, now, false, Some(&stored)).await?;
    let codes: Vec<&str> = found
        .topics
        .iter()
        .map(|topic| topic.code.as_str())
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"mode": found.mode.as_str(), "topic_codes": codes}),
    ))
}

/// `PUT /api/v1/grammar/order`.
pub async fn put_order(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || async { set_order(&state, user_id, &bytes).await };
    write(&state, user_id, "PUT", uri.path(), &headers, &bytes, action).await
}

// ---------------------------------------------------------------------------------------------
// Search.

fn query_text(uri: &Uri) -> ApiResult<String> {
    let found = query_pairs(uri).into_iter().find(|(name, _)| name == "q");
    let Some((_, text)) = found else {
        return Err(refused("q", "REQUIRED"));
    };
    let text = text.trim().to_owned();
    let length = text.chars().count();
    if length == 0 || length > MAX_QUERY_CHARS {
        return Err(refused("q", "INVALID"));
    }
    Ok(text)
}

/// `GET /api/v1/grammar/search?q=`.
pub async fn search(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let text = query_text(&uri)?;
    let mut conn = state.pool.acquire().await?;
    let map = grammar::topic_map(&mut conn, caller.user_id)
        .await
        .map_err(store_error)?;
    drop(conn);
    let searchable: Vec<Searchable<'_>> = map
        .iter()
        .map(|topic| Searchable {
            code: &topic.code,
            title_vi: &topic.title_vi,
            title_en: &topic.title_en,
            error_codes: &topic.error_codes,
        })
        .collect();
    let items: Vec<Value> = search::find(&searchable, &text)
        .into_iter()
        .filter_map(|(index, matched)| {
            let topic = map.get(index)?;
            Some(json!({
                "topic_code": topic.code,
                "title": title_json(topic),
                "level": topic.level,
                "available": topic.available,
                "matched": matched.as_str(),
            }))
        })
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<String> {
        ["GR-1-01", "GR-2-04"]
            .iter()
            .map(|c| (*c).to_owned())
            .collect()
    }

    fn fields(error: ApiError) -> Vec<(String, String)> {
        error
            .0
            .errors
            .iter()
            .map(|e| (e.field.clone(), e.code.clone()))
            .collect()
    }

    #[test]
    fn f08_r02_the_order_request_is_checked_field_by_field() {
        let ok = order_request(br#"{"mode":"custom","topic_codes":["GR-2-04"]}"#, &known());
        assert_eq!(ok.unwrap().custom, ["GR-2-04"]);
        assert!(order_request(br#"{"mode":"map"}"#, &known()).is_ok());
        assert!(order_request(br#"{"mode":"errors_first","topic_codes":["x"]}"#, &known()).is_ok());
        let cases: [(&[u8], (&str, &str)); 6] = [
            (br#"{"mode":"custom"}"#, ("topic_codes", "REQUIRED")),
            (
                br#"{"mode":"custom","topic_codes":[]}"#,
                ("topic_codes", "REQUIRED"),
            ),
            (
                br#"{"mode":"custom","topic_codes":["GR-9-99"]}"#,
                ("topic_codes", "UNKNOWN_TOPIC"),
            ),
            (
                br#"{"mode":"custom","topic_codes":["GR-1-01","GR-1-01"]}"#,
                ("topic_codes", "DUPLICATE"),
            ),
            (br#"{}"#, ("mode", "REQUIRED")),
            (br#"{"mode":"fast"}"#, ("mode", "INVALID")),
        ];
        for (body, (field, code)) in cases {
            let error = order_request(body, &known()).err().unwrap();
            assert_eq!(error.status(), 422);
            assert_eq!(fields(error), [(field.to_owned(), code.to_owned())]);
        }
    }

    #[test]
    fn f08_r02_the_search_text_is_trimmed_and_bounded() {
        let ok = |q: &str| query_text(&format!("/x?q={q}").parse().unwrap());
        assert_eq!(ok("%20art%20").unwrap(), "art");
        assert!(ok("").is_err());
        assert!(ok("%20%20").is_err());
        assert!(ok(&"a".repeat(60)).is_ok());
        assert!(ok(&"a".repeat(61)).is_err());
        assert!(query_text(&"/x".parse().unwrap()).is_err());
    }
}
