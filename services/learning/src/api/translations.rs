//! `POST /api/v1/listening/sections/{section_id}/translations`: Vietnamese and/or plain-English
//! versions of up to 20 sentences of a transcript, for the learner who may read it. Closed while
//! the learner has an exam open on the section, before anything is read (F02-R18). A translation is
//! kept per learner and per sentence text. Neither a sentence nor a translation is ever logged.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::reply::{Reply, require_key};
use crate::ai_media::{AiMediaError, JobState, Lang, SentenceText, TranslateJob, Translated};
use crate::app::AppState;
use crate::content::ContentError;
use crate::store::translations::{self, EN, NewRow, Stored, VI};

const RETRY_AFTER_SECONDS: u64 = 5;
const PENDING_RETRY_SECONDS: u64 = 3;
const POLL_EVERY: Duration = Duration::from_millis(250);
const MAX_IDS: usize = 20;
const FIELDS: [&str; 2] = ["sentence_ids", "lang"];

struct Request {
    ids: Vec<Uuid>,
    lang: Lang,
}

fn parse(bytes: &[u8]) -> ApiResult<Request> {
    let body = parse_object(bytes, &FIELDS)?;
    let mut reader = FieldReader::new();
    let mut ids: Vec<Uuid> = Vec::new();
    if let Some(items) = reader.array(&body, "sentence_ids") {
        for item in items {
            match item.as_str().and_then(|text| Uuid::parse_str(text).ok()) {
                Some(id) => ids.push(id),
                None => reader.invalid("sentence_ids"),
            }
        }
        let distinct: BTreeSet<Uuid> = ids.iter().copied().collect();
        if items.is_empty() || items.len() > MAX_IDS || distinct.len() != ids.len() {
            reader.invalid("sentence_ids");
        }
    }
    let lang = match body.get("lang") {
        None => Some(Lang::Vi),
        Some(Value::String(text)) => Lang::parse(text),
        Some(_) => None,
    };
    if lang.is_none() {
        reader.invalid("lang");
    }
    reader.finish()?;
    match lang {
        Some(lang) => Ok(Request { ids, lang }),
        None => Err(ApiError::from(Problem::internal())),
    }
}

fn hash(text: &str) -> Vec<u8> {
    Sha256::digest(text.as_bytes()).to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn internal<E: std::fmt::Display>(error: E, what: &str) -> ApiError {
    tracing::error!(error = %error, "{what}");
    ApiError::from(Problem::internal())
}

fn pending() -> Response {
    let mut response = Reply::json(StatusCode::ACCEPTED, json!({"state": "pending"}))
        .with_header(header::RETRY_AFTER, &PENDING_RETRY_SECONDS.to_string())
        .into_response();
    no_store(&mut response);
    response
}

fn no_store(response: &mut Response) {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
}

fn quota(retry_after: Duration) -> ApiError {
    ApiError::from(
        Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            code::RATE_LIMITED,
            "Too many requests.",
        )
        .with_retry_after(retry_after.as_secs().max(1)),
    )
}

/// What is known for each asked sentence, from the stored rows and from the job.
struct Known {
    by_id: BTreeMap<Uuid, Stored>,
}

impl Known {
    fn answer(&self, ids: &[Uuid], lang: Lang) -> Value {
        let mut items: Vec<Value> = Vec::new();
        let mut unavailable: Vec<Uuid> = Vec::new();
        for id in ids {
            let found = self.by_id.get(id).cloned().unwrap_or_default();
            let complete = (!lang.wants_vi() || found.vi.is_some())
                && (!lang.wants_en() || found.en.is_some());
            if !complete {
                unavailable.push(*id);
                continue;
            }
            let mut item = Map::new();
            item.insert("sentence_id".to_owned(), json!(id));
            if let (true, Some(vi)) = (lang.wants_vi(), found.vi) {
                item.insert("vi".to_owned(), Value::String(vi));
            }
            if let (true, Some(en)) = (lang.wants_en(), found.en) {
                item.insert("en".to_owned(), Value::String(en));
            }
            items.push(Value::Object(item));
        }
        json!({"lang": lang.as_str(), "items": items, "unavailable": unavailable})
    }
}

fn answer(known: &Known, ids: &[Uuid], lang: Lang) -> Response {
    let mut response = Reply::json(StatusCode::OK, known.answer(ids, lang)).into_response();
    no_store(&mut response);
    response
}

pub async fn translate_sentences(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(section_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let section_id = Uuid::parse_str(&section_id)
        .map_err(|_| ApiError::from(Problem::bad_request("The section id is not valid.")))?;
    let bytes = read_body(request_body).await?;
    let request = parse(&bytes)?;
    let user_id = caller.user_id;

    // The lock comes first: nothing is read, stored or asked while an exam is open.
    if state.lock.locked(user_id, section_id).await {
        return Err(problems::exam_in_progress());
    }
    let transcript = state
        .content
        .section_transcript(user_id, section_id, false)
        .await
        .map_err(|error| match error {
            ContentError::NotFound => ApiError::not_found(),
            ContentError::NoTranscript => problems::no_transcript(),
            ContentError::Unavailable => problems::try_again(RETRY_AFTER_SECONDS),
        })?;
    let texts: BTreeMap<Uuid, &str> = transcript
        .sentences
        .iter()
        .map(|sentence| (sentence.id, sentence.text.as_str()))
        .collect();
    if request.ids.iter().any(|id| !texts.contains_key(id)) {
        return Err(ApiError::with_errors(
            StatusCode::UNPROCESSABLE_ENTITY,
            code::VALIDATION_FAILED,
            "Validation failed",
            vec![FieldError::new("sentence_ids", "UNKNOWN_SENTENCE")],
        ));
    }
    let wanted: Vec<(Uuid, Vec<u8>)> = request
        .ids
        .iter()
        .map(|id| (*id, hash(texts.get(id).copied().unwrap_or_default())))
        .collect();
    let mut known = Known {
        by_id: translations::read(&state.pool, user_id, &wanted)
            .await
            .map_err(|error| internal(error, "cannot read the translations"))?,
    };

    let (mut need_vi, mut need_en) = (false, false);
    let mut missing: Vec<Uuid> = Vec::new();
    for id in &request.ids {
        let found = known.by_id.get(id).cloned().unwrap_or_default();
        let lacks_vi = request.lang.wants_vi() && found.vi.is_none();
        let lacks_en = request.lang.wants_en() && found.en.is_none();
        need_vi |= lacks_vi;
        need_en |= lacks_en;
        if lacks_vi || lacks_en {
            missing.push(*id);
        }
    }
    let Some(job_lang) = Lang::covering(need_vi, need_en) else {
        return Ok(answer(&known, &request.ids, request.lang));
    };

    let mut sorted: Vec<&(Uuid, Vec<u8>)> = wanted
        .iter()
        .filter(|(id, _)| missing.contains(id))
        .collect();
    sorted.sort_by_key(|(id, _)| *id);
    let mut digest = Sha256::new();
    for (id, text_hash) in sorted {
        digest.update(id.as_bytes());
        digest.update(text_hash);
    }
    let job = TranslateJob {
        user_id,
        section_id,
        lang: job_lang,
        dedupe_key: format!(
            "translate:{user_id}:{section_id}:{}:{}",
            job_lang.as_str(),
            hex(&digest.finalize())
        ),
        idempotency_key: state.ids.next_id(),
        sentences: missing
            .iter()
            .map(|id| SentenceText {
                id: *id,
                text: texts.get(id).copied().unwrap_or_default().to_owned(),
            })
            .collect(),
    };
    let job_id = state
        .ai_media
        .create_job(&job)
        .await
        .map_err(|error| match error {
            AiMediaError::QuotaExceeded { retry_after } => quota(retry_after),
            AiMediaError::Unavailable => problems::try_again(PENDING_RETRY_SECONDS),
        })?;

    let deadline = tokio::time::Instant::now() + state.translate_wait;
    let done: Vec<Translated> = loop {
        match state.ai_media.job_result(job_id).await {
            Ok(JobState::Done(items)) => break items,
            Ok(JobState::Failed) | Err(_) => {
                tracing::warn!(job_id = %job_id, "the translation job did not succeed");
                return Err(problems::try_again(PENDING_RETRY_SECONDS));
            }
            Ok(JobState::Pending) => {
                if tokio::time::Instant::now() + POLL_EVERY > deadline {
                    return Ok(pending());
                }
                tokio::time::sleep(POLL_EVERY).await;
            }
        }
    };

    let hashes: BTreeMap<Uuid, &Vec<u8>> = wanted.iter().map(|(id, h)| (*id, h)).collect();
    let mut rows: Vec<NewRow> = Vec::new();
    for item in done {
        let (Some(text_hash), true) = (hashes.get(&item.id), missing.contains(&item.id)) else {
            continue;
        };
        let entry = known.by_id.entry(item.id).or_default();
        for (lang, text, slot) in [(VI, item.vi, &mut entry.vi), (EN, item.en, &mut entry.en)] {
            let asked = if lang == VI {
                job_lang.wants_vi()
            } else {
                job_lang.wants_en()
            };
            let Some(text) = text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()) else {
                continue;
            };
            if asked && text.chars().count() <= 1000 {
                rows.push(NewRow {
                    sentence_id: item.id,
                    lang,
                    text_hash: (*text_hash).clone(),
                    body: text.clone(),
                });
                slot.get_or_insert(text);
            }
        }
    }
    if let Err(error) = translations::insert(&state.pool, user_id, &rows, state.clock.now()).await {
        tracing::error!(error = %error, "cannot keep the translations");
    }
    Ok(answer(&known, &request.ids, request.lang))
}
