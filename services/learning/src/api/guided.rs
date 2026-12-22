//! The guided 20-minute listening session (F03-R01, R23; F07-R11): `startGuidedSession`,
//! `getGuidedSession` and `updateGuidedSession`. The rules are in `crate::guided`. A session
//! shows word meanings, so all three are locked while the learner has an exam open. No
//! transaction is held across a call to another service. Words, meanings, results and positions
//! are never logged.

use std::collections::HashSet;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::body::{FieldReader, MAX_BODY_BYTES, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::daily::{etag_of, precondition_failed, version_from_if_match};
use super::error::{ApiError, ApiResult, problems};
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::idempotent::REPLAYED_HEADER;
use super::reply::Reply;
use crate::app::AppState;
use crate::content::{ContentError, KeywordSource, ListeningPart};
use crate::diagnosis::keywords::candidates;
use crate::dictionary::lookup::{Meaning, Merged};
use crate::guided::{self, MAX_LOOKUPS, MAX_POSITION_MS, STEPS, Score, Step};
use crate::identity::profile;
use crate::level::DEFAULT_LEVEL;
use crate::planner::Reason;
use crate::practice::DetailError;
use crate::store::guided::{self as store, GuidedRow, NewSession};
use crate::store::{cards, daily, listening, zone};
use crate::vocab::headword_key;
use crate::wordbook;

const RETRY_AFTER_SECONDS: u64 = 5;
/// Results asked from `practice` in one request at most.
const SETTLE_LIMIT: i64 = 5;
/// Lessons of a part tried when `content` says one is gone after listing it.
const MAX_TRIES: usize = 3;
const PRACTICE_MODE: &str = "practice";
const LISTENING: &str = "listening";

async fn locked(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    if state.lock.any_open(user_id).await {
        return Err(problems::words_locked());
    }
    Ok(())
}

fn try_again() -> ApiError {
    problems::try_again(RETRY_AFTER_SECONDS)
}

fn no_content() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "NO_CONTENT", "No content")
        .with_detail("There is no lesson to use yet.")
}

/// Asks `practice` for the results the newest sessions still wait for and keeps them. A result
/// that is not there yet, or a `practice` that does not answer, leaves it empty.
async fn settle_results(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    let waiting = {
        let mut conn = state.pool.acquire().await?;
        store::unsettled(&mut conn, user_id, SETTLE_LIMIT)
            .await
            .map_err(store_error)?
    };
    for (session_id, attempt_id, section_id, part) in waiting {
        let detail = match state
            .practice
            .attempt_detail(user_id, attempt_id, None)
            .await
        {
            Ok(detail) => detail,
            Err(DetailError::Unavailable) => break,
            Err(DetailError::NotFound | DetailError::NotGraded) => continue,
        };
        if detail.section_id != section_id || detail.mode != PRACTICE_MODE {
            continue;
        }
        let of_part = detail
            .questions
            .iter()
            .filter(|question| question.part == i32::from(part));
        let score = of_part.fold(
            Score {
                correct: 0,
                total: 0,
            },
            |score, question| Score {
                correct: score.correct + i32::from(question.correct),
                total: score.total + 1,
            },
        );
        if score.total == 0 {
            continue;
        }
        let mut conn = state.pool.acquire().await?;
        store::set_result(&mut conn, user_id, session_id, attempt_id, score)
            .await
            .map_err(store_error)?;
    }
    Ok(())
}

async fn opened_by(state: &AppState, user_id: Uuid) -> ApiResult<i32> {
    let mut conn = state.pool.acquire().await?;
    let finished = store::finished_results(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    Ok(guided::open_part(&finished))
}

/// The highest part offered to the learner now.
pub(super) async fn open_part_of(state: &AppState, user_id: Uuid) -> ApiResult<i32> {
    settle_results(state, user_id).await?;
    opened_by(state, user_id).await
}

fn meaning_of(entries: &[Merged]) -> Option<&Meaning> {
    entries
        .iter()
        .flat_map(|found| &found.entry.senses)
        .map(|sense| &sense.meaning)
        .find(|meaning| meaning.vi.is_some() || meaning.en.is_some())
}

fn score_json(score: Option<Score>) -> Value {
    score.map_or(
        Value::Null,
        |score| json!({"correct": score.correct, "total": score.total}),
    )
}

/// The `GuidedSession` of a stored session, with its `ETag`. The meanings and the cards of the
/// words are read now.
async fn render(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    status: StatusCode,
) -> ApiResult<Reply> {
    let mut conn = state.pool.acquire().await?;
    let row = store::find(&mut conn, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let previous = store::previous_result(&mut conn, user_id, session_id)
        .await
        .map_err(store_error)?;
    let entries = wordbook::find(&mut conn, &row.keywords)
        .await
        .map_err(store_error)?;
    let held = cards::word_cards(&mut conn, user_id, &row.keywords)
        .await
        .map_err(store_error)?;
    let keywords: Vec<Value> = row
        .keywords
        .iter()
        .map(|word| {
            let meaning = entries.get(word).and_then(|found| meaning_of(found));
            json!({
                "headword": word,
                "meaning": {
                    "vi": meaning.and_then(|meaning| meaning.vi.as_deref()),
                    "en": meaning.and_then(|meaning| meaning.en.as_deref()),
                },
                "card_id": held.get(word),
            })
        })
        .collect();
    let steps: Vec<Value> = STEPS
        .iter()
        .map(|(step, minutes)| json!({"step": step.as_str(), "minutes": minutes}))
        .collect();
    let body = json!({
        "session_id": row.session_id,
        "state": if row.finished { "finished" } else { "open" },
        "step": row.step.as_str(),
        "position_ms": row.position_ms,
        "steps": steps,
        "test_id": row.test_id,
        "version_id": row.version_id,
        "section_id": row.section_id,
        "part": row.part,
        "attempt_id": row.attempt_id,
        "keywords": keywords,
        "previous": score_json(previous),
        "result": score_json(row.result),
        "reason": row.reason,
    });
    Ok(Reply::json(status, body).with_header(header::ETAG, &etag_of(row.version)))
}

/// A replayed answer keeps the stored body; its `ETag` is the one the session has now.
async fn with_current_etag(state: &AppState, user_id: Uuid, response: Response) -> Response {
    if !response.headers().contains_key(REPLAYED_HEADER) {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let bytes = to_bytes(body, MAX_BODY_BYTES).await.unwrap_or_default();
    let session_id = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|body| Uuid::parse_str(body.get("session_id")?.as_str()?).ok());
    if let Some(session_id) = session_id
        && let Ok(mut conn) = state.pool.acquire().await
        && let Ok(Some(row)) = store::find(&mut conn, user_id, session_id).await
        && let Ok(value) = HeaderValue::from_str(&etag_of(row.version))
    {
        parts.headers.insert(header::ETAG, value);
    }
    Response::from_parts(parts, Body::from(bytes))
}

// ---------------------------------------------------------------------------------------------
// Starting a session.

/// The lesson to use: the highest open part that has one, never a higher part.
async fn pick(
    state: &AppState,
    user_id: Uuid,
    open_part: i32,
) -> ApiResult<Option<(i32, ListeningPart, KeywordSource)>> {
    let (used, level) = {
        let mut conn = state.pool.acquire().await?;
        let used: HashSet<(Uuid, i32)> = store::used_parts(&mut conn, user_id)
            .await
            .map_err(store_error)?
            .into_iter()
            .map(|(section_id, part)| (section_id, i32::from(part)))
            .collect();
        let level = listening::level_of(&mut conn, user_id)
            .await
            .map_err(store_error)?
            .map_or(DEFAULT_LEVEL, |stored| stored.level);
        (used, level)
    };
    for part in (1..=open_part).rev() {
        let lessons = state
            .content
            .listening_parts(user_id, part)
            .await
            .map_err(|_| try_again())?;
        for lesson in guided::ranked(&lessons, part, &used, level)
            .into_iter()
            .take(MAX_TRIES)
        {
            match state
                .content
                .keyword_source(user_id, lesson.section_id, part)
                .await
            {
                Ok(source) => return Ok(Some((part, lesson.clone(), source))),
                Err(ContentError::NotFound) => {}
                Err(_) => return Err(try_again()),
            }
        }
    }
    Ok(None)
}

/// The words of the sentences that have a meaning, the ones to look at first.
async fn keywords_of(
    state: &AppState,
    user_id: Uuid,
    source: &KeywordSource,
) -> ApiResult<Vec<String>> {
    let mut seen = HashSet::new();
    let mut words: Vec<String> = source
        .sentences
        .iter()
        .flat_map(|sentence| candidates(&sentence.text, &[]))
        .map(|word| headword_key(&word))
        .filter(|word| seen.insert(word.clone()))
        .take(MAX_LOOKUPS)
        .collect();
    let mut conn = state.pool.acquire().await?;
    let entries = wordbook::find(&mut conn, &words)
        .await
        .map_err(store_error)?;
    words.retain(|word| {
        entries
            .get(word)
            .is_some_and(|found| meaning_of(found).is_some())
    });
    let held: HashSet<String> = cards::word_cards(&mut conn, user_id, &words)
        .await
        .map_err(store_error)?
        .into_keys()
        .collect();
    Ok(guided::keywords(&words, &held))
}

async fn reason_now(state: &AppState, user_id: Uuid, now: OffsetDateTime) -> ApiResult<Reason> {
    let profile = profile::for_user(state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let days = match daily::last_listening(&mut conn, user_id, now)
        .await
        .map_err(store_error)?
    {
        Some(at) => {
            let today = zone::local_date(&mut conn, now, &profile.tz)
                .await
                .map_err(store_error)?;
            let day = zone::local_date(&mut conn, at, &profile.tz)
                .await
                .map_err(store_error)?;
            Some((today - day).whole_days().max(0))
        }
        None => None,
    };
    Ok(guided::reason(days, profile.weakest_skill.as_deref()))
}

/// The open session when there is one that can still be used.
async fn resume(state: &AppState, user_id: Uuid, now: OffsetDateTime) -> ApiResult<Option<Uuid>> {
    let found = {
        let mut conn = state.pool.acquire().await?;
        store::open(&mut conn, user_id).await.map_err(store_error)?
    };
    let Some(open) = found else {
        return Ok(None);
    };
    let source = state
        .content
        .keyword_source(user_id, open.section_id, open.part)
        .await;
    if !matches!(source, Err(ContentError::NotFound)) {
        return Ok(Some(open.session_id));
    }
    let mut conn = state.pool.acquire().await?;
    store::close(&mut conn, user_id, open.session_id, now)
        .await
        .map_err(store_error)?;
    Ok(None)
}

async fn start_now(state: &AppState, user_id: Uuid) -> ApiResult<Reply> {
    let now = now_of(state);
    settle_results(state, user_id).await?;
    if let Some(session_id) = resume(state, user_id, now).await? {
        return render(state, user_id, session_id, StatusCode::OK).await;
    }
    let open_part = opened_by(state, user_id).await?;
    let (part, lesson, source) = pick(state, user_id, open_part)
        .await?
        .ok_or_else(no_content)?;
    let keywords = keywords_of(state, user_id, &source).await?;
    let reason = reason_now(state, user_id, now).await?.to_json();
    let new = NewSession {
        session_id: state.ids.next_id(),
        user_id,
        test_id: lesson.test_id,
        version_id: source.version_id,
        section_id: lesson.section_id,
        part,
        keywords: &keywords,
        reason: &reason,
    };
    let mut conn = state.pool.acquire().await?;
    if store::insert(&mut conn, &new, now)
        .await
        .map_err(store_error)?
    {
        drop(conn);
        return render(state, user_id, new.session_id, StatusCode::CREATED).await;
    }
    // Another request made the session first.
    let other = store::open(&mut conn, user_id)
        .await
        .map_err(store_error)?
        .ok_or_else(try_again)?;
    drop(conn);
    render(state, user_id, other.session_id, StatusCode::OK).await
}

fn parse_start(bytes: &[u8]) -> ApiResult<()> {
    let map = parse_object(bytes, &["skill"])?;
    match map.get("skill") {
        None => Err(refused("skill", "REQUIRED")),
        Some(Value::String(skill)) if skill == LISTENING => Ok(()),
        Some(_) => Err(refused("skill", "INVALID")),
    }
}

/// `POST /api/v1/guided-sessions`.
pub async fn start(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    locked(&state, user_id).await?;
    let bytes = read_body(body).await?;
    let action = || async {
        parse_start(&bytes)?;
        start_now(&state, user_id).await
    };
    let response = write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await?;
    Ok(with_current_etag(&state, user_id, response).await)
}

/// `GET /api/v1/guided-sessions/{session_id}`.
pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(session_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    locked(&state, user_id).await?;
    let session_id = parse_id(&session_id)?;
    settle_results(&state, user_id).await?;
    let reply = render(&state, user_id, session_id, StatusCode::OK).await?;
    Ok(reply.into_response())
}

// ---------------------------------------------------------------------------------------------
// Changing a session.

#[derive(Debug, Default)]
struct Change {
    step: Option<Step>,
    position_ms: Option<i32>,
    attempt_id: Option<Uuid>,
    finished: bool,
}

impl Change {
    /// The first field sent, in the order of the contract.
    fn first_field(&self) -> &'static str {
        if self.step.is_some() {
            "step"
        } else if self.position_ms.is_some() {
            "position_ms"
        } else if self.attempt_id.is_some() {
            "attempt_id"
        } else {
            "finished"
        }
    }

    fn apply(&self, row: &mut GuidedRow) {
        if let Some(step) = self.step {
            if step != row.step {
                row.position_ms = 0;
            }
            row.step = step;
        }
        if let Some(position_ms) = self.position_ms {
            row.position_ms = position_ms;
        }
        if let Some(attempt_id) = self.attempt_id
            && row.attempt_id != Some(attempt_id)
        {
            row.attempt_id = Some(attempt_id);
            row.result = None;
        }
        row.finished = self.finished;
    }
}

fn parse_change(bytes: &[u8]) -> ApiResult<Change> {
    let map = parse_object(bytes, &["step", "position_ms", "attempt_id", "finished"])?;
    if map.is_empty() {
        return Err(refused("body", "INVALID"));
    }
    let mut reader = FieldReader::new();
    let mut change = Change::default();
    if let Some(value) = map.get("step") {
        change.step = value.as_str().and_then(Step::parse);
        if change.step.is_none() {
            reader.invalid("step");
        }
    }
    if let Some(value) = map.get("position_ms") {
        change.position_ms = value
            .as_i64()
            .filter(|position| (0..=MAX_POSITION_MS).contains(position))
            .and_then(|position| i32::try_from(position).ok());
        if change.position_ms.is_none() {
            reader.invalid("position_ms");
        }
    }
    if let Some(value) = map.get("attempt_id") {
        change.attempt_id = value.as_str().and_then(|text| Uuid::parse_str(text).ok());
        if change.attempt_id.is_none() {
            reader.invalid("attempt_id");
        }
    }
    if let Some(value) = map.get("finished") {
        change.finished = value.as_bool() == Some(true);
        if !change.finished {
            reader.invalid("finished");
        }
    }
    reader.finish()?;
    Ok(change)
}

/// The attempt must be the caller's own practice of Listening on the section of the session.
async fn check_attempt(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    attempt_id: Uuid,
) -> ApiResult<()> {
    let section_id = {
        let mut conn = state.pool.acquire().await?;
        store::find(&mut conn, user_id, session_id)
            .await
            .map_err(store_error)?
            .ok_or_else(ApiError::not_found)?
            .section_id
    };
    let summary = state
        .practice
        .attempt_summary(user_id, attempt_id)
        .await
        .map_err(|error| match error {
            DetailError::NotFound => ApiError::not_found(),
            DetailError::NotGraded | DetailError::Unavailable => try_again(),
        })?;
    if summary.section_id != section_id {
        return Err(ApiError::not_found());
    }
    if summary.mode != PRACTICE_MODE || summary.skill != LISTENING {
        return Err(refused("attempt_id", "INVALID"));
    }
    Ok(())
}

async fn change_now(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    headers: &HeaderMap,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let expected = match headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok())
    {
        None => {
            return Err(ApiError::from(Problem::bad_request(
                "An If-Match header with the ETag of the session is required.",
            )));
        }
        Some(raw) => version_from_if_match(raw),
    };
    let change = parse_change(bytes)?;
    if let Some(attempt_id) = change.attempt_id {
        check_attempt(state, user_id, session_id, attempt_id).await?;
    }
    let mut tx = state.pool.begin().await?;
    let mut row = store::lock(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if expected != Some(row.version) {
        return Err(precondition_failed());
    }
    if row.finished {
        return Err(ApiError::from(Problem::validation(vec![FieldError::new(
            change.first_field(),
            "ALREADY_FINISHED",
        )])));
    }
    change.apply(&mut row);
    store::save(&mut tx, user_id, &row, now_of(state))
        .await
        .map_err(store_error)?;
    tx.commit().await?;
    settle_results(state, user_id).await?;
    render(state, user_id, session_id, StatusCode::OK).await
}

/// `PATCH /api/v1/guided-sessions/{session_id}`.
pub async fn patch(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(session_id): Path<String>,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    locked(&state, user_id).await?;
    let session_id = parse_id(&session_id)?;
    let bytes = read_body(body).await?;
    let action = || async { change_now(&state, user_id, session_id, &headers, &bytes).await };
    let response = write(
        &state,
        user_id,
        "PATCH",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await?;
    Ok(with_current_etag(&state, user_id, response).await)
}
