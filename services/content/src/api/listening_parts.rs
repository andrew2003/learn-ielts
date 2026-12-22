//! What `learning` reads to build a guided listening session: the parts the learner can hear and
//! the sentences to pick words from. Neither answer holds a key, and the text of the sentences
//! never goes into a log.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use serde_json::{Value, json};
use uuid::Uuid;

use super::ai_sections::forbidden;
use super::body::{parse_id, query_pairs};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::transcript::{invalid, single};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::keyword_source::keyword_sentences;
use crate::domain::tree::Skill;
use crate::store::library::{self, LibraryError};
use crate::store::listening_parts::{self, ListeningPart};
use crate::store::transcripts;
use crate::store::tree::{StateFilter, load_latest_section};

const CALLER: &str = "learning";

/// `user_id` and `part` (1 to 4), each exactly once.
fn read_query(uri: &Uri) -> ApiResult<(Uuid, i32)> {
    let pairs = query_pairs(uri);
    let user_id = match single(&pairs, "user_id")? {
        None => return Err(invalid("user_id", "REQUIRED")),
        Some(text) => Uuid::parse_str(text).map_err(|_| invalid("user_id", "INVALID"))?,
    };
    let part = match single(&pairs, "part")? {
        None => return Err(invalid("part", "REQUIRED")),
        Some(text) => text
            .parse::<i32>()
            .ok()
            .filter(|part| (1..=4).contains(part))
            .ok_or_else(|| invalid("part", "INVALID"))?,
    };
    Ok((user_id, part))
}

fn part_json(row: &ListeningPart) -> Value {
    let ai_made = row.source_kind == "ai_made";
    json!({
        "test_id": row.test_id,
        "section_id": row.section_id,
        "version_id": row.version_id,
        "source": if ai_made { "ai_made" } else { "own" },
        "level": if ai_made { row.level } else { None },
        "has_transcript": row.has_transcript,
        "done": row.done,
        "created_at": rfc3339(row.created_at),
        "number": row.number,
    })
}

/// `GET /internal/v1/listening/parts`
pub async fn get_listening_parts(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    uri: Uri,
) -> ApiResult<Response> {
    if caller.service != CALLER {
        return Err(forbidden());
    }
    let (user_id, part) = read_query(&uri)?;
    let rows = listening_parts::list(&state.pool, user_id, part).await?;
    let items: Vec<Value> = rows.iter().map(part_json).collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}

/// `GET /internal/v1/sections/{section_id}/keyword-source`
pub async fn get_keyword_source(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    Path(section_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    if caller.service != CALLER {
        return Err(forbidden());
    }
    let section_id = parse_id(&section_id)?;
    let (user_id, part) = read_query(&uri)?;
    let (test_id, skill) = library::section_test(&state.pool, user_id, section_id)
        .await?
        .filter(|(_, skill)| *skill == Skill::Listening)
        .ok_or_else(ApiError::not_found)?;
    match library::get_test(&state.pool, user_id, test_id).await {
        Ok(_) => {}
        Err(LibraryError::Withdrawn) => return Err(ApiError::not_found()),
        Err(other) => return Err(other.into()),
    }
    let tree = load_latest_section(&state.pool, user_id, test_id, skill, StateFilter::Complete)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let content = &tree.content;
    let asked = content
        .groups
        .iter()
        .any(|group| group.part == part && !group.questions.is_empty());
    if !asked || !content.audio.iter().any(|file| file.part == part) {
        return Err(ApiError::not_found());
    }
    let version_id = tree.head.version_id;
    let ids = transcripts::transcript_ids(&state.pool, version_id).await?;
    let sentences: Vec<Value> = keyword_sentences(content, &ids, part, user_id)
        .into_iter()
        .map(|sentence| json!({"id": sentence.id, "text": sentence.text}))
        .collect();
    let body = json!({
        "section_id": section_id,
        "version_id": version_id,
        "sentences": sentences,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
