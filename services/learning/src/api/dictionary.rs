//! `GET /api/v1/dictionary/lookup`: a word in the open dictionaries, closed while the learner
//! has any exam open (F02-R08). The query is what the learner is reading or hearing: it is
//! never logged.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::to_value;

use super::body::query_pairs;
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::dictionary::lookup::{
    Candidate, Lookup, MAX_ENTRIES, MAX_SUGGESTIONS, StoredEntry, credit, merge, nearest,
};
use crate::dictionary::{LinkKind, vietnamese};
use crate::store::dictionary;
use crate::vocab::headword_key;

const MAX_QUERY_CHARS: usize = 60;

pub async fn lookup(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let query = query_of(&uri)?;
    if state.lock.any_open(caller.user_id).await {
        return Err(problems::words_locked());
    }
    let found = answer(&state, query).await?;
    let body = to_value(&found).map_err(|_| ApiError::from(Problem::internal()))?;
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `q`: 1 to 60 characters after trimming, no control characters.
fn query_of(uri: &Uri) -> ApiResult<String> {
    let refused =
        |code: &str| ApiError::from(Problem::validation(vec![FieldError::new("q", code)]));
    let (_, value) = query_pairs(uri)
        .into_iter()
        .find(|(name, _)| name == "q")
        .ok_or_else(|| refused("REQUIRED"))?;
    let query = value.trim();
    let length = query.chars().count();
    if length == 0 || length > MAX_QUERY_CHARS || query.chars().any(char::is_control) {
        return Err(refused("INVALID"));
    }
    Ok(query.to_owned())
}

async fn answer(state: &AppState, query: String) -> ApiResult<Lookup> {
    let key = headword_key(&query);
    // One hop: another spelling of the word, or the lemma of an inflected form.
    let links = dictionary::links_from(&state.pool, &key)
        .await
        .map_err(store_error)?;
    let mut spellings = Vec::new();
    let mut lemmas = Vec::new();
    for (target, kind) in links {
        match kind {
            LinkKind::Alt => spellings.push(target),
            LinkKind::Form => lemmas.push(target),
        }
    }
    lemmas.retain(|lemma| !spellings.contains(lemma));
    let mut keys = vec![key.clone()];
    keys.extend(spellings.iter().chain(&lemmas).cloned());
    let rows = dictionary::entries_of(&state.pool, &keys)
        .await
        .map_err(store_error)?;
    let of = |word: &str| -> Vec<&StoredEntry> {
        rows.iter().filter(|row| row.headword_key == word).collect()
    };

    let mut own = of(&key);
    let other: Vec<&StoredEntry> = spellings.iter().flat_map(|word| of(word)).collect();
    // The other spelling's entries are shown under the spelling that was asked.
    let shown_as = (!other.is_empty()).then_some(key.as_str());
    own.extend(other);
    let mut merged = merge(&own, shown_as);
    for lemma in &lemmas {
        merged.extend(merge(&of(lemma), None));
    }
    merged.truncate(MAX_ENTRIES);

    let suggested = suggest(state, &key, merged.is_empty()).await?;
    let mut sources: BTreeSet<_> = merged
        .iter()
        .flat_map(|entry| entry.sources.iter().copied())
        .collect();
    sources.extend(
        suggested
            .iter()
            .flat_map(|word| word.sources.iter().copied()),
    );
    Ok(Lookup {
        query,
        entries: merged.into_iter().map(|entry| entry.entry).collect(),
        suggestions: suggested.into_iter().map(|word| word.word).collect(),
        attribution: sources.into_iter().map(credit).collect(),
    })
}

/// Vietnamese typed with its marks gives the English words that mean exactly that. Anything
/// else is helped only when nothing was found: close spellings, then Vietnamese typed without
/// marks. A suggestion is never looked up for the learner.
async fn suggest(state: &AppState, key: &str, nothing_found: bool) -> ApiResult<Vec<Candidate>> {
    if vietnamese::has_marks(key) {
        return dictionary::meant_by(&state.pool, key, MAX_SUGGESTIONS)
            .await
            .map_err(store_error);
    }
    if !nothing_found {
        return Ok(Vec::new());
    }
    let words = state
        .speller
        .candidates(&state.pool)
        .await
        .map_err(store_error)?;
    let typed = key.to_owned();
    // Measuring every word takes long enough to hold up other requests.
    let mut suggested = tokio::task::spawn_blocking(move || nearest(&typed, &words))
        .await
        .map_err(|_| ApiError::from(Problem::internal()))?;
    let plain = vietnamese::plain(key);
    let unmarked = dictionary::meant_by_unmarked(&state.pool, &plain, MAX_SUGGESTIONS)
        .await
        .map_err(store_error)?;
    for word in unmarked {
        if suggested.iter().all(|known| known.key != word.key) {
            suggested.push(word);
        }
    }
    suggested.truncate(MAX_SUGGESTIONS);
    Ok(suggested)
}
