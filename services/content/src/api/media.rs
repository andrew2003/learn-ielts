//! `createMediaLinks`: time-limited links to audio files and page images.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{Reply, require_key};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::filetype::Kind;
use crate::domain::limits::{AUDIO_LINK_TTL, PAGE_LINK_TTL};
use crate::store::files;

const MAX_ITEMS: usize = 50;

enum Target {
    Audio(Uuid),
    Page(Uuid),
}

fn parse_items(bytes: &[u8]) -> ApiResult<Vec<Target>> {
    let map = parse_object(bytes, &["items"])?;
    let mut reader = FieldReader::new();
    let items = reader.array(&map, "items");
    let mut targets = Vec::new();
    if items.is_some_and(|list| list.is_empty() || list.len() > MAX_ITEMS) {
        reader.invalid("items");
    }
    for (index, item) in items.into_iter().flatten().enumerate() {
        let kind = item.get("type").and_then(Value::as_str);
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok());
        match (kind, id) {
            (Some("audio"), Some(id)) => targets.push(Target::Audio(id)),
            (Some("page"), Some(id)) => targets.push(Target::Page(id)),
            _ => reader.invalid(&format!("items[{index}]")),
        }
    }
    reader.finish()?;
    Ok(targets)
}

pub async fn create_media_links(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let bytes = read_body(body).await?;
    let targets = parse_items(&bytes)?;
    let owner = caller.user_id;
    let now = state.clock.now();

    let mut wanted: Vec<(String, std::time::Duration, Duration)> = Vec::new();
    for target in &targets {
        match target {
            Target::Audio(id) => {
                let file = files::get_owned(&state.pool, owner, *id)
                    .await?
                    .filter(|file| file.kind == Kind::Audio)
                    .ok_or_else(ApiError::not_found)?;
                wanted.push((
                    file.storage_key,
                    AUDIO_LINK_TTL,
                    Duration::seconds(i64::try_from(AUDIO_LINK_TTL.as_secs()).unwrap_or(0)),
                ));
            }
            Target::Page(id) => {
                let key = crate::store::imports::page_key(&state.pool, owner, *id)
                    .await?
                    .ok_or_else(ApiError::not_found)?;
                wanted.push((
                    key,
                    PAGE_LINK_TTL,
                    Duration::seconds(i64::try_from(PAGE_LINK_TTL.as_secs()).unwrap_or(0)),
                ));
            }
        }
    }
    let mut items = Vec::new();
    for (key, ttl, lifetime) in wanted {
        let url = state.objects.presign_get(&key, ttl).await?;
        items.push(json!({"url": url, "expires_at": rfc3339(now + lifetime)}));
    }
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}
