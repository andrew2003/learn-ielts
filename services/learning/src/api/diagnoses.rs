//! The diagnosis of wrong answers: the queue, the prompt, the suggestion and the save (F03-R06,
//! F03-R10, F03-R11, F03-R19, F03-R22). The attempt must be the caller's: `practice` says so (it
//! answers `404` for another learner's attempt). The prompt and the suggestion carry transcript
//! text, so they are closed while an exam is open on the section (F02-R18). Answers and keys are
//! never logged.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use common::taxonomy::{Cause, Skill};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use time::Duration;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::cards::save_error;
use super::error::{ApiError, ApiResult, problems};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use crate::app::AppState;
use crate::cards;
use crate::diagnose_api::{self, Facts, build_queue, diagnosis_json, partner_of, suggestion_json};
use crate::diagnosis::keywords::{candidates, keywords};
use crate::diagnosis::{BlankAnswer, Diagnosis, KeywordCheck, diagnose};
use crate::error_words::context_of;
use crate::practice::{AttemptDetail, DetailError, DetailQuestion, Evidence};
use crate::store::cards as cards_store;
use crate::store::diagnoses::{self, Instance, NewDiagnosis};
use crate::store::patterns::{self, Move, PatternKey};
use crate::store::{error_instances, error_words, graded_events};
use crate::vocab::headword_key;
use crate::wordbook;

const RETRY_AFTER_SECONDS: u64 = 5;
const DEFAULT_LIMIT: usize = 5;
const MAX_LIMIT: usize = 40;
const RECENT_DAYS: i64 = 14;
const MAX_ANSWER_CHARS: usize = 200;
const MAX_REPLAYS: i64 = 50;
const MAX_KEYWORD_CHECKS: usize = 3;
const MAX_KEYWORD_CHARS: usize = 60;
const FACT_FIELDS: [&str; 6] = [
    "user_answer",
    "replays",
    "speed",
    "keyword_checks",
    "blank_reason",
    "guessed",
];
const SAVE_FIELDS: [&str; 12] = [
    "user_answer",
    "replays",
    "speed",
    "keyword_checks",
    "blank_reason",
    "guessed",
    "op_id",
    "transcript_shown_after",
    "final_cause",
    "fix",
    "duration_ms",
    "add_unknown_words",
];
const FIX_KINDS: [&str; 4] = ["dictation", "shadowing", "drill", "none"];
const FIX_STATES: [&str; 3] = ["later", "now", "done"];

/// The newest grade of an attempt of this learner, once its errors are in the log.
async fn load_detail(
    state: &AppState,
    user_id: Uuid,
    attempt_id: Uuid,
) -> ApiResult<AttemptDetail> {
    let detail = state
        .practice
        .attempt_detail(user_id, attempt_id, None)
        .await
        .map_err(|error| match error {
            DetailError::NotFound => ApiError::not_found(),
            DetailError::NotGraded => problems::not_graded(),
            DetailError::Unavailable => problems::try_again(RETRY_AFTER_SECONDS),
        })?;
    if detail.skill != "listening" {
        return Err(ApiError::not_found());
    }
    let mut conn = state.pool.acquire().await?;
    if !graded_events::is_applied(&mut conn, user_id, attempt_id)
        .await
        .map_err(store_error)?
    {
        return Err(problems::not_graded());
    }
    Ok(detail)
}

struct Loaded {
    detail: AttemptDetail,
    instances: Vec<Instance>,
}

async fn load(state: &AppState, user_id: Uuid, attempt_id: Uuid) -> ApiResult<Loaded> {
    let detail = load_detail(state, user_id, attempt_id).await?;
    let since = state.clock.now() - Duration::days(RECENT_DAYS);
    let mut conn = state.pool.acquire().await?;
    let instances = diagnoses::of_attempt(&mut conn, user_id, attempt_id, since)
        .await
        .map_err(store_error)?;
    Ok(Loaded { detail, instances })
}

/// The wrong question to diagnose: not in the grade is `404`, answered right is `422`, and one
/// that is removed or left out is `404`.
fn wrong_question(loaded: &Loaded, question_id: Uuid) -> ApiResult<(&DetailQuestion, &Instance)> {
    let question = loaded
        .detail
        .questions
        .iter()
        .find(|question| question.question_id == question_id)
        .ok_or_else(ApiError::not_found)?;
    if question.correct {
        return Err(ApiError::with_errors(
            StatusCode::UNPROCESSABLE_ENTITY,
            common::problem::code::VALIDATION_FAILED,
            "Validation failed",
            vec![FieldError::new("question_id", "NOT_A_WRONG_ANSWER")],
        ));
    }
    let instance = loaded
        .instances
        .iter()
        .find(|instance| {
            instance.question_id == question_id && diagnose_api::is_candidate(instance)
        })
        .ok_or_else(ApiError::not_found)?;
    Ok((question, instance))
}

fn limit_of(uri: &Uri) -> ApiResult<usize> {
    let mut limit = DEFAULT_LIMIT;
    for (name, value) in query_pairs(uri) {
        if name == "limit" {
            limit = value
                .parse::<usize>()
                .ok()
                .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                .ok_or_else(|| {
                    ApiError::from(Problem::validation(vec![FieldError::new(
                        "limit", "INVALID",
                    )]))
                })?;
        }
    }
    Ok(limit)
}

pub async fn list_queue(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(attempt_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let attempt_id = parse_id(&attempt_id)?;
    let limit = limit_of(&uri)?;
    let loaded = load(&state, caller.user_id, attempt_id).await?;
    let mut conn = state.pool.acquire().await?;
    let done = diagnoses::done_questions(&mut conn, caller.user_id, attempt_id)
        .await
        .map_err(store_error)?;
    drop(conn);
    let items = build_queue(&loaded.instances, &loaded.detail, &done);
    let remaining = items.len().saturating_sub(limit);
    let queue: Vec<Value> = items
        .iter()
        .take(limit)
        .map(|item| {
            json!({
                "question_id": item.question_id,
                "number": item.number,
                "part": item.part,
                "question_type": item.question_type,
                "state": if item.done { "done" } else { "pending" },
                "reasons": item.reasons,
                "pair_question_id": item.pair_question_id,
            })
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"limit": limit, "queue": queue, "remaining": remaining}),
    )
    .into_response())
}

fn evidence_json(question: &DetailQuestion) -> Option<Value> {
    let evidence = question.evidence.as_ref()?;
    let text: String = evidence
        .text
        .chars()
        .take(diagnose_api::MAX_EVIDENCE_CHARS)
        .collect();
    let mut out = json!({"sentence_id": Value::Null, "part": question.part, "text": text});
    if let (Some(start), Some(end), Value::Object(map)) =
        (evidence.start_ms, evidence.end_ms, &mut out)
    {
        map.insert("start_ms".to_owned(), json!(start));
        map.insert("end_ms".to_owned(), json!(end));
    }
    Some(out)
}

async fn locked(state: &AppState, user_id: Uuid, loaded: &Loaded) -> ApiResult<()> {
    if state.lock.locked(user_id, loaded.detail.section_id).await {
        return Err(problems::exam_in_progress());
    }
    Ok(())
}

pub async fn get_prompt(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path((attempt_id, question_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let attempt_id = parse_id(&attempt_id)?;
    let question_id = parse_id(&question_id)?;
    let loaded = load(&state, caller.user_id, attempt_id).await?;
    locked(&state, caller.user_id, &loaded).await?;
    let (question, instance) = wrong_question(&loaded, question_id)?;
    let partner = partner_of(instance, &loaded.instances, &loaded.detail);
    let first = diagnose_api::build_input(instance, &loaded.detail, None, None)
        .map(|input| diagnose(&input));
    let mut conn = state.pool.acquire().await?;
    let found = match &question.evidence {
        Some(evidence) => {
            let all = candidates(&evidence.text, &question.accepted);
            let held = cards_store::held_words(&mut conn, caller.user_id, &all)
                .await
                .map_err(store_error)?;
            keywords(&evidence.text, &question.accepted, &held)
        }
        None => Vec::new(),
    };
    let saved = diagnoses::latest_of_question(&mut conn, caller.user_id, attempt_id, question_id)
        .await
        .map_err(store_error)?;
    let mut body = json!({
        "question_id": question_id,
        "number": instance.question_number,
        "part": instance.part,
        "question_type": instance.question_type,
        "pair_question_ids": partner.map(|other| other.question_id).into_iter().collect::<Vec<_>>(),
        "has_evidence": question.evidence.is_some(),
        "keywords": found.iter().map(|word| json!({"word": word})).collect::<Vec<_>>(),
        "first_suggestion": suggestion_json(first.as_ref()),
    });
    if let Value::Object(map) = &mut body {
        if let Some(evidence) = evidence_json(question) {
            map.insert("evidence".to_owned(), evidence);
        }
        if let Some(saved) = &saved {
            map.insert("saved".to_owned(), diagnosis_json(saved));
        }
    }
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// The facts of a body, checked, and the values to keep.
struct ParsedFacts {
    facts: Facts,
    user_answer: Option<Value>,
    speed: f64,
    keyword_checks: Value,
    blank_reason: Option<&'static str>,
}

fn parse_user_answer(reader: &mut FieldReader, map: &Map<String, Value>) -> Option<Value> {
    match map.get("user_answer") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.chars().count() <= MAX_ANSWER_CHARS => Some(json!(text)),
        Some(Value::Array(items))
            if items.len() <= 10
                && items.iter().all(|item| {
                    item.as_str()
                        .is_some_and(|text| text.chars().count() <= MAX_ANSWER_CHARS)
                }) =>
        {
            Some(Value::Array(items.clone()))
        }
        Some(_) => {
            reader.invalid("user_answer");
            None
        }
    }
}

fn parse_facts(reader: &mut FieldReader, map: &Map<String, Value>) -> Option<ParsedFacts> {
    let user_answer = parse_user_answer(reader, map);
    let replays = reader.integer(map, "replays").and_then(|value| {
        if (0..=MAX_REPLAYS).contains(&value) {
            u32::try_from(value).ok()
        } else {
            reader.invalid("replays");
            None
        }
    });
    let speed = match map.get("speed") {
        None => {
            reader.extend(vec![FieldError::new("speed", "REQUIRED")]);
            None
        }
        Some(value) => match value.as_f64().filter(|speed| (0.5..=2.0).contains(speed)) {
            Some(speed) => Some(speed),
            None => {
                reader.invalid("speed");
                None
            }
        },
    };
    let checks = reader.array(map, "keyword_checks").and_then(|items| {
        if items.len() > MAX_KEYWORD_CHECKS {
            reader.invalid("keyword_checks");
            return None;
        }
        let mut out = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let name = format!("keyword_checks[{index}]");
            let parsed = item.as_object().and_then(|check| {
                if check.keys().any(|key| key != "word" && key != "known") {
                    return None;
                }
                let word = check.get("word")?.as_str()?;
                let known = match check.get("known")? {
                    Value::Null => None,
                    Value::Bool(known) => Some(*known),
                    _ => return None,
                };
                (1..=MAX_KEYWORD_CHARS)
                    .contains(&word.chars().count())
                    .then(|| KeywordCheck {
                        word: word.to_owned(),
                        known,
                    })
            });
            match parsed {
                Some(check) => out.push(check),
                None => reader.invalid(&name),
            }
        }
        Some(out)
    });
    let (blank_answer, blank_reason) = match map.get("blank_reason") {
        None | Some(Value::Null) => (None, None),
        Some(Value::String(text)) if text == "NOT_IN_TIME" => {
            (Some(BlankAnswer::NotInTime), Some("NOT_IN_TIME"))
        }
        Some(Value::String(text)) if text == "DID_NOT_KNOW" => {
            (Some(BlankAnswer::DidNotKnow), Some("DID_NOT_KNOW"))
        }
        Some(_) => {
            reader.extend(vec![FieldError::new(
                "blank_reason",
                "INVALID_BLANK_REASON",
            )]);
            (None, None)
        }
    };
    let guessed = match map.get("guessed") {
        Some(Value::Bool(guessed)) => Some(*guessed),
        None => {
            reader.extend(vec![FieldError::new("guessed", "REQUIRED")]);
            None
        }
        Some(_) => {
            reader.invalid("guessed");
            None
        }
    };
    let (replays, speed, checks, guessed) = (replays?, speed?, checks?, guessed?);
    Some(ParsedFacts {
        facts: Facts {
            user_answer: user_answer.clone(),
            replays,
            keyword_checks: checks.clone(),
            blank_answer,
            guessed,
        },
        user_answer,
        speed,
        keyword_checks: json!(
            checks
                .iter()
                .map(|check| json!({"word": check.word, "known": check.known}))
                .collect::<Vec<_>>()
        ),
        blank_reason,
    })
}

pub async fn suggest_cause(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path((attempt_id, question_id)): Path<(String, String)>,
    request_body: Body,
) -> ApiResult<Response> {
    super::reply::require_key(&headers)?;
    let attempt_id = parse_id(&attempt_id)?;
    let question_id = parse_id(&question_id)?;
    let bytes = read_body(request_body).await?;
    let map = parse_object(&bytes, &FACT_FIELDS)?;
    let mut reader = FieldReader::new();
    let parsed = parse_facts(&mut reader, &map);
    reader.finish()?;
    let parsed = parsed.ok_or_else(|| ApiError::from(Problem::internal()))?;
    let loaded = load(&state, caller.user_id, attempt_id).await?;
    locked(&state, caller.user_id, &loaded).await?;
    let (_, instance) = wrong_question(&loaded, question_id)?;
    let partner = partner_of(instance, &loaded.instances, &loaded.detail);
    let partner_accepted = partner.map(|other| diagnose_api::accepted_of(other.correct.as_ref()));
    let result = diagnose_api::build_input(
        instance,
        &loaded.detail,
        Some(&parsed.facts),
        partner_accepted.as_deref(),
    )
    .map(|input| diagnose(&input));
    Ok(Reply::json(StatusCode::OK, suggestion_json(result.as_ref())).into_response())
}

struct Save {
    op_id: Uuid,
    parsed: ParsedFacts,
    transcript_shown_after: Option<i32>,
    final_cause: Cause,
    fix: Option<Value>,
    fix_state: Option<&'static str>,
    duration_ms: i32,
    add_unknown_words: bool,
}

fn parse_fix(
    reader: &mut FieldReader,
    map: &Map<String, Value>,
) -> (Option<Value>, Option<&'static str>) {
    match map.get("fix") {
        None | Some(Value::Null) => (None, None),
        Some(Value::Object(fix)) => {
            let kind = fix.get("kind").and_then(Value::as_str);
            let state = fix.get("state").and_then(Value::as_str);
            let unknown = fix.keys().any(|key| key != "kind" && key != "state");
            match (kind, state) {
                (Some(kind), Some(state))
                    if !unknown && FIX_KINDS.contains(&kind) && FIX_STATES.contains(&state) =>
                {
                    let state_static = FIX_STATES
                        .iter()
                        .find(|candidate| **candidate == state)
                        .copied();
                    (Some(json!({"kind": kind, "state": state})), state_static)
                }
                _ => {
                    reader.invalid("fix");
                    (None, None)
                }
            }
        }
        Some(_) => {
            reader.invalid("fix");
            (None, None)
        }
    }
}

fn parse_save(bytes: &[u8]) -> ApiResult<Save> {
    let map = parse_object(bytes, &SAVE_FIELDS)?;
    let mut reader = FieldReader::new();
    let parsed = parse_facts(&mut reader, &map);
    let op_id = reader.string(&map, "op_id").and_then(|text| {
        Uuid::parse_str(text).ok().or_else(|| {
            reader.invalid("op_id");
            None
        })
    });
    let transcript_shown_after = match map.get("transcript_shown_after") {
        None | Some(Value::Null) => None,
        Some(value) => match value
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n >= 0)
        {
            Some(number) => Some(number),
            None => {
                reader.invalid("transcript_shown_after");
                None
            }
        },
    };
    let final_cause = reader.string(&map, "final_cause").and_then(|text| {
        let cause =
            Cause::parse(text).filter(|cause| Cause::for_skill(Skill::Listening).contains(cause));
        if cause.is_none() {
            reader.extend(vec![FieldError::new("final_cause", "INVALID_CAUSE")]);
        }
        cause
    });
    let (fix, fix_state) = parse_fix(&mut reader, &map);
    let duration_ms = reader.integer(&map, "duration_ms").and_then(|value| {
        let converted = i32::try_from(value).ok().filter(|v| *v >= 0);
        if converted.is_none() {
            reader.invalid("duration_ms");
        }
        converted
    });
    let add_unknown_words = match map.get("add_unknown_words") {
        None => true,
        Some(Value::Bool(add)) => *add,
        Some(_) => {
            reader.invalid("add_unknown_words");
            true
        }
    };
    reader.finish()?;
    match (parsed, op_id, final_cause, duration_ms) {
        (Some(parsed), Some(op_id), Some(final_cause), Some(duration_ms)) => Ok(Save {
            op_id,
            parsed,
            transcript_shown_after,
            final_cause,
            fix,
            fix_state,
            duration_ms,
            add_unknown_words,
        }),
        _ => Err(ApiError::from(Problem::internal())),
    }
}

pub async fn save_diagnosis(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    Path((attempt_id, question_id)): Path<(String, String)>,
    request_body: Body,
) -> ApiResult<Response> {
    super::reply::require_key(&headers)?;
    let attempt_id = parse_id(&attempt_id)?;
    let question_id = parse_id(&question_id)?;
    let bytes = read_body(request_body).await?;
    let save = parse_save(&bytes)?;
    let path = format!("/api/v1/attempts/{attempt_id}/diagnoses/{question_id}");
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: &path,
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || {
        store_diagnosis(&state, caller.user_id, attempt_id, question_id, save)
    })
    .await
}

/// The words of the sentence the learner said they do not know become cards, due today.
/// Anything that is not a word the keyword step could have asked about is left alone.
async fn add_words(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    detail: &AttemptDetail,
    question: &DetailQuestion,
    evidence: &Evidence,
    save: &Save,
) -> ApiResult<()> {
    let asked = candidates(&evidence.text, &question.accepted);
    let words: BTreeSet<String> = save
        .parsed
        .facts
        .keyword_checks
        .iter()
        .filter(|check| check.known == Some(false))
        .map(|check| headword_key(&check.word))
        .filter(|word| asked.contains(word))
        .collect();
    let keys: Vec<String> = words.iter().cloned().collect();
    let mut entries = wordbook::find(tx, &keys).await.map_err(store_error)?;
    for word in words {
        let context = context_of(
            state.ids.next_id(),
            detail.section_id,
            detail.attempt_id,
            evidence,
        );
        let found = entries.remove(&word).unwrap_or_default();
        cards::learn_again(state, tx, user_id, &word, context, &found)
            .await
            .map_err(save_error)?;
    }
    Ok(())
}

async fn store_diagnosis(
    state: &AppState,
    user_id: Uuid,
    attempt_id: Uuid,
    question_id: Uuid,
    save: Save,
) -> ApiResult<Reply> {
    let loaded = load(state, user_id, attempt_id).await?;
    let (question, instance) = wrong_question(&loaded, question_id)?;
    let partner = partner_of(instance, &loaded.instances, &loaded.detail);
    let partner_accepted = partner.map(|other| diagnose_api::accepted_of(other.correct.as_ref()));
    let system_cause = diagnose_api::build_input(
        instance,
        &loaded.detail,
        Some(&save.parsed.facts),
        partner_accepted.as_deref(),
    )
    .map(|input| diagnose(&input))
    .and_then(|result| match result {
        Diagnosis::Suggest { cause, .. } => Some(cause.as_str()),
        _ => None,
    });
    let ids: Vec<Uuid> = std::iter::once(instance.question_id)
        .chain(partner.map(|other| other.question_id))
        .collect();
    let targets: Vec<&Instance> = std::iter::once(instance).chain(partner).collect();
    let now = state.clock.now();
    let diagnosis_id = state.ids.next_id();
    let mut tx = state.pool.begin().await?;
    let inserted = diagnoses::insert(
        &mut tx,
        &NewDiagnosis {
            id: diagnosis_id,
            user_id,
            attempt_id,
            question_ids: &ids,
            op_id: save.op_id,
            user_answer: save.parsed.user_answer.as_ref(),
            replays: i32::try_from(save.parsed.facts.replays).unwrap_or(0),
            speed: save.parsed.speed,
            transcript_shown_after: save.transcript_shown_after,
            keyword_checks: &save.parsed.keyword_checks,
            system_cause,
            final_cause: save.final_cause.as_str(),
            blank_reason: save.parsed.blank_reason,
            guessed: save.parsed.facts.guessed,
            fix: save.fix.as_ref(),
            duration_ms: save.duration_ms,
            now,
        },
    )
    .await
    .map_err(store_error)?;
    if !inserted {
        drop(tx);
        let mut conn = state.pool.acquire().await?;
        let stored = diagnoses::by_op(&mut conn, user_id, save.op_id)
            .await
            .map_err(store_error)?
            .filter(|stored| {
                stored.attempt_id == attempt_id && stored.question_ids.contains(&question_id)
            })
            .ok_or_else(|| {
                ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    common::problem::code::IDEMPOTENCY_MISMATCH,
                    "This operation id belongs to another diagnosis.",
                )
            })?;
        return Ok(Reply::json(StatusCode::OK, diagnosis_json(&stored))
            .with_header(HeaderName::from_static("idempotent-replayed"), "true"));
    }
    // A spelling slip makes a card of the answer; an unknown word does so only when the
    // keyword step did not name the words that were unknown.
    let named = save
        .parsed
        .facts
        .keyword_checks
        .iter()
        .any(|check| check.known == Some(false));
    let adds_answer = match save.final_cause {
        Cause::Spelling => true,
        Cause::UnknownWord => !named,
        _ => false,
    };
    for target in targets {
        if save.parsed.facts.guessed {
            error_instances::mark_guessed(&mut tx, user_id, target.id, system_cause, now)
                .await
                .map_err(store_error)?;
            continue;
        }
        error_instances::set_user_cause(
            &mut tx,
            user_id,
            target.id,
            system_cause,
            save.final_cause.as_str(),
            now,
        )
        .await
        .map_err(store_error)?;
        let code = target
            .question_type
            .as_deref()
            .map_or_else(|| "OTHER".to_owned(), str::to_ascii_uppercase);
        let pattern = patterns::move_error(
            &mut tx,
            &Move {
                instance_id: target.id,
                key: PatternKey {
                    user_id,
                    skill: "listening",
                    code: &code,
                    cause: save.final_cause.as_str(),
                },
                new_id: state.ids.next_id(),
                occurred_at: target.occurred_at,
                old_pattern: target.pattern_id,
                now,
            },
        )
        .await
        .map_err(store_error)?;
        if matches!(save.fix_state, Some("now" | "done")) {
            patterns::start_fixing(&mut tx, user_id, pattern, now)
                .await
                .map_err(store_error)?;
        }
        patterns::progress(&mut tx, user_id, "listening", &code, now)
            .await
            .map_err(store_error)?;
        if adds_answer {
            error_words::ask_again(&mut tx, user_id, target.id, now)
                .await
                .map_err(store_error)?;
        }
    }
    if save.add_unknown_words
        && let Some(evidence) = &question.evidence
    {
        add_words(
            state,
            &mut tx,
            user_id,
            &loaded.detail,
            question,
            evidence,
            &save,
        )
        .await?;
    }
    tx.commit().await?;
    let mut conn = state.pool.acquire().await?;
    let stored = diagnoses::by_op(&mut conn, user_id, save.op_id)
        .await
        .map_err(store_error)?
        .ok_or_else(|| ApiError::from(Problem::internal()))?;
    Ok(Reply::json(StatusCode::CREATED, diagnosis_json(&stored)))
}
