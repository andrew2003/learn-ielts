//! The owner reads and corrects the transcript of a section (F03-R05):
//! `GET` and `PATCH /api/v1/sections/{section_id}/transcript`. Only the owner of the test may.
//! The body holds the text of the speech, so it never goes into a log.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::Problem;
use serde_json::{Value, json};
use uuid::Uuid;

use super::body::{parse_id, parse_object, read_body_up_to};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{Call, Reply, run};
use super::sections::{etag, parse_revision};
use crate::app::AppState;
use crate::domain::transcript::LOW_CONFIDENCE;
use crate::domain::transcript_edit;
use crate::store::Ctx;
use crate::store::transcripts::{self, EditError, Editable, EditablePart, EditableSentence};

/// A pasted transcript may hold 200 000 characters.
const MAX_PATCH_BYTES: usize = 1024 * 1024;

impl From<EditError> for ApiError {
    fn from(error: EditError) -> Self {
        match error {
            EditError::PreconditionFailed => super::error::problems::precondition_failed(),
            EditError::Invalid(errors) => Self::from(Problem::validation(errors)),
            EditError::Database(error) => Self::from(error),
        }
    }
}

fn no_transcript() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "NO_TRANSCRIPT", "No transcript")
}

fn body_of(section_id: Uuid, editable: &Editable) -> Value {
    json!({
        "section_id": section_id,
        "revision": editable.revision,
        "parts": editable.parts.iter().map(part_body).collect::<Vec<_>>(),
    })
}

fn part_body(part: &EditablePart) -> Value {
    let mut body = json!({
        "part": part.part,
        "source": part.source.as_str(),
        "sentences": part.sentences.iter().map(sentence_body).collect::<Vec<_>>(),
    });
    if let (Some(embed), Some(map)) = (&part.embed, body.as_object_mut()) {
        map.insert(
            "embed".to_owned(),
            json!({"provider": embed.provider, "video_id": embed.video_id}),
        );
    }
    body
}

fn sentence_body(sentence: &EditableSentence) -> Value {
    let mut body = json!({
        "seq": sentence.seq,
        "text": sentence.text,
        "source": sentence.source.as_str(),
        "words": sentence.words.iter().map(|word| json!({
            "text": word.text,
            "start_ms": word.start_ms,
            "end_ms": word.end_ms,
            "low_confidence": word.confidence.is_some_and(|c| c < LOW_CONFIDENCE),
        })).collect::<Vec<_>>(),
    });
    if let (Some(start), Some(end), Some(map)) =
        (sentence.start_ms, sentence.end_ms, body.as_object_mut())
    {
        map.insert("start_ms".to_owned(), json!(start));
        map.insert("end_ms".to_owned(), json!(end));
    }
    body
}

async fn read_reply(state: &AppState, section_id: Uuid, version_id: Uuid) -> ApiResult<Reply> {
    let mut conn = state.pool.acquire().await?;
    let editable = transcripts::editable(&mut conn, version_id).await?;
    if editable.parts.is_empty() {
        return Err(no_transcript());
    }
    Ok(Reply::json(StatusCode::OK, body_of(section_id, &editable))
        .with_header(header::ETAG, &etag(editable.revision)))
}

/// `GET /api/v1/sections/{section_id}/transcript`
pub async fn get_section_transcript(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(section_id): Path<String>,
) -> ApiResult<Response> {
    let section_id = parse_id(&section_id)?;
    let version_id = transcripts::newest_version(&state.pool, caller.user_id, section_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(read_reply(&state, section_id, version_id)
        .await?
        .into_response())
}

/// `PATCH /api/v1/sections/{section_id}/transcript`
pub async fn edit_section_transcript(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(section_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let section_id = parse_id(&section_id)?;
    let bytes = read_body_up_to(body, MAX_PATCH_BYTES).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "PATCH",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let version_id = transcripts::newest_version(&state.pool, owner, section_id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        let if_match = headers
            .get(header::IF_MATCH)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| ApiError::from(Problem::bad_request("If-Match is required.")))?;
        let if_match = parse_revision(if_match);
        let map = parse_object(&bytes, &["ops"])?;
        let ops = transcript_edit::parse(&map)
            .map_err(|errors| ApiError::from(Problem::validation(errors)))?;
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let mut tx = state.pool.begin().await?;
        transcripts::apply_ops(&mut tx, ctx, version_id, if_match, &ops).await?;
        tx.commit().await?;
        read_reply(&state, section_id, version_id).await
    })
    .await
}
