//! The transcript of a section for `learning`
//! (`GET /internal/v1/sections/{section_id}/transcript?user_id=&audio=`). Only a service may ask.
//! The body holds the text of the speech and short-lived links, so it never goes into a log.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use super::body::{parse_id, query_pairs};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::limits::AUDIO_LINK_TTL;
use crate::domain::playback::plan;
use crate::domain::transcript::{SentenceOut, build, is_embedded};
use crate::store::library::{self, LibraryError};
use crate::store::tree::{StateFilter, load_latest_section};
use crate::store::{files, transcripts};

struct Query {
    user_id: Uuid,
    audio: bool,
}

pub(super) fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

/// The value of a query parameter that may be given once. Given twice is refused.
pub(super) fn single<'a>(pairs: &'a [(String, String)], name: &str) -> ApiResult<Option<&'a str>> {
    let mut found = pairs.iter().filter(|(key, _)| key == name);
    match (found.next(), found.next()) {
        (None, _) => Ok(None),
        (Some((_, value)), None) => Ok(Some(value.as_str())),
        (Some(_), Some(_)) => Err(invalid(name, "INVALID")),
    }
}

fn read_query(uri: &Uri) -> ApiResult<Query> {
    let pairs = query_pairs(uri);
    let user_id = match single(&pairs, "user_id")? {
        None => return Err(invalid("user_id", "REQUIRED")),
        Some(text) => Uuid::parse_str(text).map_err(|_| invalid("user_id", "INVALID"))?,
    };
    let audio = match single(&pairs, "audio")? {
        None | Some("true") => true,
        Some("false") => false,
        Some(_) => return Err(invalid("audio", "INVALID")),
    };
    Ok(Query { user_id, audio })
}

fn sentence_json(sentence: &SentenceOut) -> Value {
    json!({
        "id": sentence.id,
        "part": sentence.part,
        "index": sentence.index,
        "text": sentence.text,
        "speaker": sentence.speaker,
        "start_ms": sentence.start_ms,
        "end_ms": sentence.end_ms,
        "question_numbers": sentence.question_numbers,
        "words": sentence.words.iter().map(|word| json!({
            "text": word.text,
            "start_ms": word.start_ms,
            "end_ms": word.end_ms,
            "low_confidence": word.low_confidence,
        })).collect::<Vec<_>>(),
    })
}

fn no_transcript() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "NO_TRANSCRIPT", "No transcript")
}

/// `GET /internal/v1/sections/{section_id}/transcript`
pub async fn get_section_transcript(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    Path(section_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let section_id = parse_id(&section_id)?;
    let query = read_query(&uri)?;
    let user_id = query.user_id;
    let (test_id, skill) = library::section_test(&state.pool, user_id, section_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    match library::get_test(&state.pool, user_id, test_id).await {
        Ok(_) => {}
        Err(LibraryError::Withdrawn) => return Err(super::error::problems::withdrawn()),
        Err(other) => return Err(other.into()),
    }
    let tree = load_latest_section(&state.pool, user_id, test_id, skill, StateFilter::Complete)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let version_id = tree.head.version_id;
    let ids = transcripts::transcript_ids(&state.pool, version_id).await?;
    let sentences = build(&tree.content, &ids);
    if sentences.is_empty() {
        return Err(no_transcript());
    }
    let mut audio = Vec::new();
    if query.audio {
        let now = state.clock.now();
        let lifetime = Duration::seconds(i64::try_from(AUDIO_LINK_TTL.as_secs()).unwrap_or(0));
        let parts: BTreeSet<i32> = tree.content.audio.iter().map(|file| file.part).collect();
        for part in parts {
            let Some(first) = tree
                .content
                .audio
                .iter()
                .filter(|file| file.part == part)
                .min_by_key(|file| file.position)
            else {
                continue;
            };
            let file = files::get_owned(&state.pool, user_id, first.file_id)
                .await?
                .ok_or_else(|| {
                    tracing::error!("a complete version points at a file that is gone");
                    ApiError::from(Problem::internal())
                })?;
            let url = state
                .objects
                .presign_get(&file.storage_key, AUDIO_LINK_TTL)
                .await?;
            let playing = plan(&tree.content.audio, &tree.content.audio_edits, part);
            audio.push(json!({
                "part": part,
                "url": url,
                "expires_at": rfc3339(now + lifetime),
                "duration_ms": i32::try_from(playing.play_duration_ms).unwrap_or(i32::MAX),
            }));
        }
    }
    let embeds: Vec<Value> = tree
        .content
        .embeds
        .iter()
        .filter(|embed| is_embedded(&tree.content, embed.part))
        .map(|embed| {
            json!({
                "part": embed.part,
                "embed": {"provider": embed.provider, "video_id": embed.video_id},
            })
        })
        .collect();
    let body = json!({
        "section_id": section_id,
        "version_id": version_id,
        "embeds": embeds,
        "audio": audio,
        "sentences": sentences.iter().map(sentence_json).collect::<Vec<_>>(),
    });
    let mut response = Reply::json(StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
