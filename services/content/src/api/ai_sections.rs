//! Listening lessons written by AI (F03-R04): `POST /internal/v1/ai-sections` stores one as a test
//! of the learner, `GET /internal/v1/sections/candidates` picks lessons by level. Nothing here
//! logs a sentence, an answer or a label.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use uuid::Uuid;

use super::body::{parse_object, query_pairs};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::lesson::parse_lesson;
use crate::store::Ctx;
use crate::store::ai_lessons::{self, IngestError};

const WRITERS: [&str; 2] = ["ai-media", "learning"];
const MAX_BODY_BYTES: usize = 256 * 1024;
const DEFAULT_LIMIT: i64 = 5;
const MAX_LIMIT: i64 = 20;

pub(super) fn forbidden() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "FORBIDDEN",
        "This service may not do this.",
    )
}

fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

fn id_member(map: &serde_json::Map<String, Value>, name: &str) -> ApiResult<Uuid> {
    match map.get(name) {
        None => Err(invalid(name, "REQUIRED")),
        Some(Value::String(text)) => Uuid::parse_str(text).map_err(|_| invalid(name, "INVALID")),
        Some(_) => Err(invalid(name, "INVALID")),
    }
}

/// `POST /internal/v1/ai-sections`
pub async fn create_ai_section(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    body: Body,
) -> ApiResult<Response> {
    if !WRITERS.contains(&caller.service.as_str()) {
        return Err(forbidden());
    }
    let bytes = axum::body::to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                "The request body is too large.",
            )
        })?;
    let map = parse_object(&bytes, &["user_id", "job_id", "lesson"])?;
    let user_id = id_member(&map, "user_id")?;
    let job_id = id_member(&map, "job_id")?;
    let Some(lesson) = map.get("lesson") else {
        return Err(invalid("lesson", "REQUIRED"));
    };
    let lesson =
        parse_lesson(lesson).map_err(|errors| ApiError::from(Problem::validation(errors)))?;
    let ctx = Ctx {
        now: state.clock.now(),
        ids: state.ids.as_ref(),
    };
    let (stored, created) = ai_lessons::ingest(&state.pool, ctx, user_id, job_id, &lesson)
        .await
        .map_err(|error| match error {
            IngestError::OtherOwner => ApiError::new(
                StatusCode::CONFLICT,
                "JOB_CONFLICT",
                "This job belongs to another person.",
            ),
            IngestError::Invalid => ApiError::from(Problem::validation(vec![FieldError::new(
                "lesson", "INVALID",
            )])),
            IngestError::Database(error) => ApiError::from(error),
        })?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(Reply::json(
        status,
        json!({
            "test_id": stored.test_id,
            "section_id": stored.section_id,
            "version_id": stored.version_id,
        }),
    )
    .into_response())
}

struct Query {
    user_id: Uuid,
    level: i16,
    limit: i64,
    audio_ready: bool,
}

fn read_query(uri: &Uri) -> ApiResult<Query> {
    let pairs = query_pairs(uri);
    let once = |name: &str| -> ApiResult<Option<&str>> {
        let mut found = pairs.iter().filter(|(key, _)| key == name);
        match (found.next(), found.next()) {
            (None, _) => Ok(None),
            (Some((_, value)), None) => Ok(Some(value.as_str())),
            (Some(_), Some(_)) => Err(invalid(name, "INVALID")),
        }
    };
    let user_id = match once("user_id")? {
        None => return Err(invalid("user_id", "REQUIRED")),
        Some(text) => Uuid::parse_str(text).map_err(|_| invalid("user_id", "INVALID"))?,
    };
    if once("skill")? != Some("listening") {
        return Err(invalid("skill", "INVALID"));
    }
    let level = match once("level")? {
        None => return Err(invalid("level", "REQUIRED")),
        Some(text) => text
            .parse::<i16>()
            .ok()
            .filter(|n| (1..=4).contains(n))
            .ok_or_else(|| invalid("level", "INVALID"))?,
    };
    let limit = match once("limit")? {
        None => DEFAULT_LIMIT,
        Some(text) => text
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=MAX_LIMIT).contains(n))
            .ok_or_else(|| invalid("limit", "INVALID"))?,
    };
    let audio_ready = match once("audio")? {
        None => false,
        Some("ready") => true,
        Some(_) => return Err(invalid("audio", "INVALID")),
    };
    Ok(Query {
        user_id,
        level,
        limit,
        audio_ready,
    })
}

/// `GET /internal/v1/sections/candidates`
pub async fn get_section_candidates(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    uri: Uri,
) -> ApiResult<Response> {
    if caller.service != "learning" {
        return Err(forbidden());
    }
    let query = read_query(&uri)?;
    let rows = ai_lessons::candidates(
        &state.pool,
        query.user_id,
        query.level,
        query.limit,
        query.audio_ready,
    )
    .await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut item = json!({
                "test_id": row.test_id,
                "section_id": row.section_id,
                "version_id": row.version_id,
                "title": row.title,
                "source": "ai_made",
                "level": row.level,
                "audio": if row.audio_ready { "ready" } else { "missing" },
                "created_at": rfc3339(row.created_at),
            });
            if let Value::Object(map) = &mut item {
                for (name, value) in [
                    ("topic", &row.topic),
                    ("context", &row.context),
                    ("accent", &row.accent),
                ] {
                    if let Some(value) = value {
                        map.insert(name.to_owned(), json!(value));
                    }
                }
            }
            item
        })
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}
