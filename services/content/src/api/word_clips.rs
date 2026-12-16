//! Where a word is said in one learner's audio, for `learning`
//! (`GET /internal/v1/transcripts/search?user_id=&word=&limit=`). Only a service may ask. The
//! word, the sentences and the links never go into a log.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use super::body::query_pairs;
use super::caller::ServiceCaller;
use super::error::ApiResult;
use super::idempotent::Reply;
use super::transcript::{invalid, single};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::limits::AUDIO_LINK_TTL;
use crate::domain::word_search::{Placed, Search, heard, place, shuffle, spread};
use crate::store::labels;
use crate::store::word_clips::{self, Candidate, Material};

const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 50;
const PER_SECTION: usize = 3;

struct Query {
    user_id: Uuid,
    search: Search,
    limit: usize,
}

fn read_query(uri: &Uri) -> ApiResult<Query> {
    let pairs = query_pairs(uri);
    let user_id = match single(&pairs, "user_id")? {
        None => return Err(invalid("user_id", "REQUIRED")),
        Some(text) => Uuid::parse_str(text).map_err(|_| invalid("user_id", "INVALID"))?,
    };
    let search = match single(&pairs, "word")? {
        None => return Err(invalid("word", "REQUIRED")),
        Some(word) => Search::parse(word).ok_or_else(|| invalid("word", "INVALID"))?,
    };
    let limit = match single(&pairs, "limit")? {
        None => DEFAULT_LIMIT,
        Some(text) => text
            .parse()
            .ok()
            .filter(|limit| (1..=MAX_LIMIT).contains(limit))
            .ok_or_else(|| invalid("limit", "INVALID"))?,
    };
    Ok(Query {
        user_id,
        search,
        limit,
    })
}

struct Match<'a> {
    candidate: &'a Candidate,
    sentence_id: Uuid,
    part: i32,
    text: String,
    placed: Placed,
}

/// The matching sentences of one section that can be played, in random order.
fn matches_of<'a>(
    candidate: &'a Candidate,
    material: &Material,
    search: &Search,
    seed: Uuid,
    file_is_gone: &mut bool,
) -> Vec<Match<'a>> {
    let Some(version) = material.versions.get(&candidate.version_id) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for sentence in heard(&version.content, &version.transcript_ids) {
        if !search.matches(&sentence.text) {
            continue;
        }
        let Some(placed) = place(
            &version.content.audio,
            sentence.part,
            sentence.source_start_ms,
            sentence.source_end_ms,
        ) else {
            continue;
        };
        if !material.keys.contains_key(&placed.file_id) {
            *file_is_gone = true;
            continue;
        }
        found.push(Match {
            candidate,
            sentence_id: sentence.id,
            part: sentence.part,
            text: sentence.text,
            placed,
        });
    }
    shuffle(&mut found, seed, |found| found.sentence_id);
    found
}

async fn find(state: &AppState, query: &Query) -> ApiResult<Vec<Value>> {
    let pattern = query.search.sql_pattern();
    let candidates = word_clips::candidates(&state.pool, query.user_id, &pattern).await?;
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let version_ids: Vec<Uuid> = candidates.iter().map(|c| c.version_id).collect();
    let test_ids: Vec<Uuid> = candidates.iter().map(|c| c.test_id).collect();
    let material = word_clips::material(&state.pool, query.user_id, &version_ids).await?;
    let labels = labels::load(&state.pool, query.user_id, &test_ids).await?;
    let seed = state.ids.next_id();
    let mut file_is_gone = false;
    let sections = candidates
        .iter()
        .map(|candidate| matches_of(candidate, &material, &query.search, seed, &mut file_is_gone))
        .collect();
    if file_is_gone {
        tracing::error!("a section names an audio file that is gone");
    }

    let lifetime = Duration::seconds(i64::try_from(AUDIO_LINK_TTL.as_secs()).unwrap_or(0));
    let expires_at = rfc3339(state.clock.now() + lifetime);
    let mut links: HashMap<Uuid, String> = HashMap::new();
    let mut items = Vec::new();
    for found in spread(sections, PER_SECTION, query.limit) {
        let file_id = found.placed.file_id;
        let Some(key) = material.keys.get(&file_id) else {
            continue;
        };
        let url = match links.get(&file_id) {
            Some(url) => url.clone(),
            None => {
                let url = state.objects.presign_get(key, AUDIO_LINK_TTL).await?;
                links.insert(file_id, url.clone());
                url
            }
        };
        let accent = i16::try_from(found.part).ok().and_then(|part| {
            let of_test = labels.labels.get(&found.candidate.test_id)?;
            Some(of_test.accent(part)?.value)
        });
        items.push(json!({
            "test_id": found.candidate.test_id,
            "test_title": found.candidate.test_title,
            "section_id": found.candidate.section_id,
            "version_id": found.candidate.version_id,
            "sentence_id": found.sentence_id,
            "part": found.part,
            "text": found.text,
            "accent": accent,
            "audio": {"url": url, "expires_at": expires_at},
            "start_ms": found.placed.start_ms,
            "end_ms": found.placed.end_ms,
        }));
    }
    Ok(items)
}

/// `GET /internal/v1/transcripts/search`
pub async fn search_transcript_clips(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let query = read_query(&uri)?;
    let items = find(&state, &query).await?;
    let mut response = Reply::json(StatusCode::OK, json!({"items": items})).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
