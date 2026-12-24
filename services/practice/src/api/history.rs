//! `GET /api/v1/history`: the submitted attempts of the caller (F12-R08). Scores only, never an
//! answer or a key.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::audit::{decode_cursor, encode_cursor};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::body::{field_error, query_pairs};
use super::caller::UserCaller;
use super::error::ApiResult;
use super::idempotent::Reply;
use super::views::timestamp;
use crate::app::AppState;
use crate::store::history::{self, Entry, Filter};

const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 50;
const MAX_TEST_IDS: usize = 100;
const SKILLS: [&str; 4] = ["listening", "reading", "writing", "speaking"];
const MODES: [&str; 2] = ["exam", "practice"];

fn choice(field: &str, value: &str, allowed: &[&'static str]) -> ApiResult<&'static str> {
    allowed
        .iter()
        .find(|item| **item == value)
        .copied()
        .ok_or_else(|| field_error(field, "INVALID"))
}

fn instant(field: &str, value: &str) -> ApiResult<OffsetDateTime> {
    OffsetDateTime::parse(value, &Rfc3339).map_err(|_| field_error(field, "INVALID"))
}

fn parse(uri: &Uri) -> ApiResult<(Filter, i64)> {
    let mut filter = Filter::default();
    let mut limit = DEFAULT_LIMIT;
    let mut test_ids = Vec::new();
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "skill" => filter.skill = Some(choice("skill", &value, &SKILLS)?),
            "mode" => filter.mode = Some(choice("mode", &value, &MODES)?),
            "from" => filter.from = Some(instant("from", &value)?),
            "to" => filter.to = Some(instant("to", &value)?),
            "test_id" => test_ids
                .push(Uuid::parse_str(&value).map_err(|_| field_error("test_id", "INVALID"))?),
            "limit" => {
                limit = value
                    .parse()
                    .ok()
                    .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                    .ok_or_else(|| field_error("limit", "INVALID"))?;
            }
            "cursor" => {
                filter.after =
                    Some(decode_cursor(&value).ok_or_else(|| field_error("cursor", "INVALID"))?);
            }
            _ => {}
        }
    }
    if test_ids.len() > MAX_TEST_IDS {
        return Err(field_error("test_id", "TOO_MANY"));
    }
    if !test_ids.is_empty() {
        filter.test_ids = Some(test_ids);
    }
    if let (Some(from), Some(to)) = (filter.from, filter.to)
        && from >= to
    {
        return Err(field_error("to", "INVALID"));
    }
    Ok((filter, limit))
}

fn entry(found: &Entry) -> Value {
    json!({
        "attempt_id": found.id,
        "skill": found.skill,
        "mode": found.mode,
        "state": found.state,
        "test_id": found.test_id,
        "section_id": found.section_id,
        "version_id": found.version_id,
        "submitted_at": timestamp(found.submitted_at),
        "raw": found.raw,
        "max": found.max,
        "band": found.band,
        "flags": found.flags,
        "source_kind": found.source_kind,
    })
}

/// `GET /api/v1/history`
pub async fn list(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let (filter, limit) = parse(&uri)?;
    let mut conn = state.pool.acquire().await?;
    let found = history::page(&mut conn, caller.user_id, &filter, limit + 1).await?;
    drop(conn);
    let shown = usize::try_from(limit).unwrap_or(0);
    let more = found.len() > shown;
    let page: Vec<Entry> = found.into_iter().take(shown).collect();
    let next_cursor = page
        .last()
        .filter(|_| more)
        .map(|last| encode_cursor((last.submitted_at, last.id)));
    let body = json!({
        "items": page.iter().map(entry).collect::<Vec<_>>(),
        "next_cursor": next_cursor,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
