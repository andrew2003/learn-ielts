//! Learning collocations step by step (F07-R23 to R26): notice, contrast, recall and produce a
//! new phrase, and meet a learned one again when it is due. Both calls show meanings, so both are
//! closed while the learner has any exam open (F02-R18). Every query carries the caller's
//! `user_id`. Phrases, sentences and typed answers are never logged.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::Problem;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{invalid, words_open, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::dictionary::lookup::distance;
use crate::store::cards::{self as card_store, NewContext};
use crate::store::collocations::{self as store, Answer, Collocation};
use crate::store::reviews::{self, Item, NewReview};
use crate::store::sentence_checks::{self as checks, NewCheck};
use crate::vocab::card::{self, MAX_CONTEXTS, Origin};
use crate::vocab::collocation::{
    self, Asked, DEFAULT_SESSION, MAX_ANSWER_CHARS, MAX_SESSION, Step,
};
use crate::vocab::schedule::local_date;
use crate::vocab::{Game, Memory, Rating};

/// Sentences of one learner checked in a study day, and the longest text kept for a check.
const CHECKS_PER_DAY: i64 = 20;
const MAX_CHECKED_CHARS: usize = 500;

/// The time of the manual or system clock, cut to what the database keeps.
fn now_of(state: &AppState) -> OffsetDateTime {
    let now = state.clock.now();
    let micros = now.nanosecond() / 1000 * 1000;
    now.replace_nanosecond(micros).unwrap_or(now)
}

/// A revisit is asked of a phrase whose steps were done when it was put in the session.
fn asked_of(revisit: bool, found: &Collocation) -> Asked {
    if revisit {
        Asked::Revisit
    } else {
        found.step.asked()
    }
}

/// The right and the wrong pairing, in an order that stays the same within a session.
fn choices(session_id: Uuid, found: &Collocation) -> Vec<Value> {
    let Some(wrong) = &found.wrong_pairing else {
        return Vec::new();
    };
    let mut choices = vec![
        json!({"text": found.phrase, "correct": true}),
        json!({"text": wrong, "correct": false}),
    ];
    if (session_id.as_u128() ^ found.id.as_u128()).count_ones() % 2 == 1 {
        choices.reverse();
    }
    choices
}

/// What one step of a phrase shows: never the phrase where it is to be typed.
async fn item_json(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    found: &Collocation,
    asked: Asked,
) -> ApiResult<Value> {
    let ids = [found.id];
    let contexts = card_store::contexts_of(tx, user_id, &ids)
        .await
        .map_err(store_error)?;
    let sentences: Vec<&str> = contexts
        .get(&found.id)
        .into_iter()
        .flatten()
        .map(|context| context.sentence.as_str())
        .collect();
    let mut accepted = vec![found.phrase.as_str()];
    accepted.extend(found.variants.iter().map(String::as_str));
    let sentence = match asked {
        Asked::Notice => sentences.first().map(|sentence| (*sentence).to_owned()),
        Asked::Contrast | Asked::Produce => None,
        Asked::Recall => sentences
            .iter()
            .find_map(|sentence| collocation::blanked(sentence, &accepted)),
        Asked::Revisit => {
            let memories = card_store::memories_of(tx, user_id, &ids)
                .await
                .map_err(store_error)?;
            let reps = memories
                .get(&found.id)
                .into_iter()
                .flatten()
                .find(|memory| memory.memory == Memory::Use)
                .and_then(|memory| usize::try_from(memory.reps).ok())
                .unwrap_or(0);
            reps.checked_rem(sentences.len())
                .and_then(|index| sentences.get(index))
                .and_then(|sentence| collocation::blanked(sentence, &accepted))
        }
    };
    let shows_phrase = matches!(asked, Asked::Notice | Asked::Produce);
    let choices = if asked == Asked::Contrast {
        choices(session_id, found)
    } else {
        Vec::new()
    };
    Ok(json!({
        "collocation_id": found.id,
        "step": asked.as_str(),
        "is_new": asked != Asked::Revisit,
        "pattern": found.pattern.as_str(),
        "l1_match": found.l1_match.as_str(),
        "meaning": {"vi": found.meaning_vi, "en": found.meaning_en},
        "phrase": shows_phrase.then_some(&found.phrase),
        "sentence": sentence,
        "choices": choices,
    }))
}

/// The session with what is left of it; `left` is `(card, is a revisit)` in order.
async fn session_json(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    left: &[(Uuid, bool)],
) -> ApiResult<Value> {
    let ids: Vec<Uuid> = left.iter().map(|(card_id, _)| *card_id).collect();
    let found = store::by_ids(tx, user_id, &ids)
        .await
        .map_err(store_error)?;
    let mut items = Vec::with_capacity(left.len());
    let mut revisits = 0;
    for (card_id, revisit) in left {
        let Some(phrase) = found.get(card_id) else {
            continue;
        };
        let asked = asked_of(*revisit, phrase);
        revisits += usize::from(asked == Asked::Revisit);
        items.push(item_json(tx, user_id, session_id, phrase, asked).await?);
    }
    Ok(json!({
        "id": session_id,
        "new_count": items.len() - revisits,
        "revisit_count": revisits,
        "items": items,
    }))
}

fn session_limit(bytes: &[u8]) -> ApiResult<usize> {
    let map = parse_object(bytes, &["limit"])?;
    match map.get("limit") {
        None => Ok(DEFAULT_SESSION),
        Some(value) => value
            .as_u64()
            .and_then(|limit| usize::try_from(limit).ok())
            .filter(|limit| (1..=MAX_SESSION).contains(limit))
            .ok_or_else(|| invalid("limit")),
    }
}

/// Today's unfinished session of the learner, or a new one.
async fn open(state: &AppState, user_id: Uuid, limit: usize) -> ApiResult<Reply> {
    let now = now_of(state);
    let today = local_date(now);
    let mut tx = state.pool.begin().await?;
    store::lock_learner(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    if let Some((session_id, day)) = store::open_session(&mut tx, user_id)
        .await
        .map_err(store_error)?
    {
        let left = store::left(&mut tx, user_id, session_id)
            .await
            .map_err(store_error)?;
        if day == today && !left.is_empty() {
            let body = session_json(&mut tx, user_id, session_id, &left).await?;
            tx.commit().await?;
            return Ok(Reply::json(StatusCode::OK, body));
        }
        store::finish_session(&mut tx, user_id, session_id, now)
            .await
            .map_err(store_error)?;
    }

    let candidates = store::candidates(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    let phrases_today = store::started_on(&mut tx, user_id, today)
        .await
        .map_err(store_error)?;
    let words_today = store::words_started_on(&mut tx, user_id, today)
        .await
        .map_err(store_error)?;
    let new_left = collocation::new_allowance(
        usize::try_from(phrases_today).unwrap_or(usize::MAX),
        usize::try_from(words_today).unwrap_or(usize::MAX),
    );
    let chosen = collocation::pick(candidates, limit, new_left, now);
    let body = if chosen.is_empty() {
        json!({"id": null, "items": [], "new_count": 0, "revisit_count": 0})
    } else {
        let session_id = state.ids.next_id();
        store::insert_session(&mut tx, user_id, session_id, today, &chosen, now)
            .await
            .map_err(store_error)?;
        let left = store::left(&mut tx, user_id, session_id)
            .await
            .map_err(store_error)?;
        session_json(&mut tx, user_id, session_id, &left).await?
    };
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, body))
}

/// `POST /api/v1/collocations/sessions`.
pub async fn start(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let bytes = read_body(body).await?;
    let action = || async { open(&state, user_id, session_limit(&bytes)?).await };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

struct Given {
    op_id: Uuid,
    card_id: Uuid,
    step: Asked,
    value: String,
    elapsed_ms: i32,
}

fn given(bytes: &[u8]) -> ApiResult<Given> {
    let map = parse_object(
        bytes,
        &["op_id", "collocation_id", "step", "value", "elapsed_ms"],
    )?;
    let mut reader = FieldReader::new();
    let mut id_of = |field: &str| {
        let id = reader.string(&map, field).map(Uuid::parse_str)?;
        if id.is_err() {
            reader.invalid(field);
        }
        id.ok()
    };
    let op_id = id_of("op_id");
    let card_id = id_of("collocation_id");
    let step = reader.string(&map, "step").and_then(|name| {
        let step = Asked::parse(name);
        if step.is_none() {
            reader.invalid("step");
        }
        step
    });
    let value = reader.string(&map, "value").and_then(|value| {
        let value =
            card::clean(value, true).filter(|text| text.chars().count() <= MAX_ANSWER_CHARS);
        if value.is_none() {
            reader.invalid("value");
        }
        value
    });
    let elapsed = map.get("elapsed_ms").map(|value| {
        let elapsed = value.as_u64();
        if elapsed.is_none() {
            reader.invalid("elapsed_ms");
        }
        elapsed.map_or(0, |ms| i32::try_from(ms).unwrap_or(i32::MAX))
    });
    reader.finish()?;
    let (Some(op_id), Some(card_id), Some(step), Some(value)) = (op_id, card_id, step, value)
    else {
        return Err(ApiError::from(Problem::internal()));
    };
    Ok(Given {
        op_id,
        card_id,
        step,
        value,
        elapsed_ms: elapsed.unwrap_or(0),
    })
}

/// What an answer is worth at the step it was given.
struct Judged {
    correct: bool,
    accepted: Vec<String>,
    feedback: Option<&'static str>,
    /// The memory the answer reviews.
    reviews: Option<Memory>,
    /// The step the phrase moves to.
    moves_to: Option<Step>,
    /// The phrase is over in this session.
    finished: bool,
    /// What is kept of the answer.
    kept: String,
}

/// The typed answer is one edit away from an accepted one.
fn is_close(typed: &str, accepted: &[String]) -> bool {
    let typed: Vec<char> = typed.chars().collect();
    accepted.iter().any(|phrase| {
        let wanted: Vec<char> = collocation::typed(phrase).chars().collect();
        distance(&typed, &wanted) == Some(1)
    })
}

fn judge(asked: Asked, value: &str, found: &Collocation) -> Judged {
    let mut judged = Judged {
        correct: true,
        accepted: Vec::new(),
        feedback: None,
        reviews: None,
        moves_to: None,
        finished: false,
        kept: String::new(),
    };
    match asked {
        Asked::Notice => judged.moves_to = Some(Step::Contrast),
        Asked::Contrast => {
            judged.correct = found.wrong_pairing.is_none()
                || collocation::typed(value) == collocation::typed(&found.phrase);
            judged.accepted = vec![found.phrase.clone()];
            judged.reviews = Some(Memory::Read);
            judged.moves_to = Some(Step::Recall);
            judged.kept = value.trim().to_owned();
        }
        Asked::Recall | Asked::Revisit => {
            let typed = collocation::typed(value);
            judged.accepted = std::iter::once(&found.phrase)
                .chain(&found.variants)
                .cloned()
                .collect();
            judged.correct = judged
                .accepted
                .iter()
                .any(|phrase| collocation::typed(phrase) == typed);
            if !judged.correct && is_close(&typed, &judged.accepted) {
                judged.feedback = Some("CLOSE_SPELLING");
            }
            judged.reviews = Some(Memory::Use);
            if asked == Asked::Revisit {
                judged.finished = true;
            } else if judged.correct {
                judged.moves_to = Some(Step::Produce);
            }
            judged.kept = typed;
        }
        Asked::Produce => {
            judged.correct = collocation::is_used_in(&found.phrase, value);
            if judged.correct {
                judged.moves_to = Some(Step::Done);
                judged.finished = true;
            } else {
                judged.feedback = Some("PHRASE_MISSING");
            }
            judged.kept = value.trim().to_owned();
        }
    }
    judged.kept = judged.kept.chars().take(MAX_ANSWER_CHARS).collect();
    judged
}

fn wrong_step() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "WRONG_STEP",
        "The collocation is at another step",
    )
    .with_detail("Start the session again to get the step it is at.")
}

/// Keeps the learner's sentence with the phrase. A phrase with as many sentences as it may have
/// keeps the answer only.
async fn keep_sentence(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    value: &str,
    now: OffsetDateTime,
) -> ApiResult<()> {
    let Some(sentence) = card::clean(value, true) else {
        return Ok(());
    };
    let context = NewContext {
        id: state.ids.next_id(),
        sentence,
        source_kind: Origin::Manual,
        section_id: None,
        attempt_id: None,
        times: None,
    };
    card_store::add_context(tx, user_id, card_id, &context, MAX_CONTEXTS, now)
        .await
        .map_err(store_error)?;
    card_store::bump(tx, user_id, card_id, now)
        .await
        .map_err(store_error)
}

/// Queues the check of the sentence; the step has passed whatever comes of it.
async fn ask_check(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    given: &Given,
    now: OffsetDateTime,
) -> ApiResult<()> {
    let Some(sentence) = card::clean(&given.value, true) else {
        return Ok(());
    };
    let sentence: String = sentence.chars().take(MAX_CHECKED_CHARS).collect();
    let check = NewCheck {
        card_id,
        op_id: given.op_id,
        sentence: &sentence,
        study_day: local_date(now),
    };
    checks::add(tx, user_id, &check, CHECKS_PER_DAY, now)
        .await
        .map_err(store_error)
}

/// One answer, recorded once. The session and the phrase stay locked until it is written.
async fn record(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    given: Given,
) -> ApiResult<Reply> {
    let now = now_of(state);
    let mut tx = state.pool.begin().await?;
    let mine = store::lock_session(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?;
    if !mine {
        return Err(ApiError::not_found());
    }
    let stored = store::answered(&mut tx, user_id, given.op_id)
        .await
        .map_err(store_error)?;
    if let Some(result) = stored {
        return Ok(Reply::json(StatusCode::OK, result));
    }
    let item = store::session_item(&mut tx, user_id, session_id, given.card_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let mut found = store::lock(&mut tx, user_id, given.card_id)
        .await
        .map_err(store_error)?
        .filter(|found| found.deleted_at.is_none() && found.state != "suspended")
        .ok_or_else(ApiError::not_found)?;
    let asked = asked_of(item.revisit, &found);
    if item.done || given.step != asked {
        return Err(wrong_step());
    }

    let judged = judge(asked, &given.value, &found);
    if let Some(memory) = judged.reviews {
        let rating = if judged.correct {
            Rating::Good
        } else {
            Rating::Again
        };
        let review = Item::Review(NewReview {
            op_id: given.op_id,
            card_id: found.id,
            memory,
            game: Game::Flashcard,
            rating,
            elapsed_ms: given.elapsed_ms,
            reviewed_at: now,
        });
        reviews::record(&mut tx, user_id, &[review], now)
            .await
            .map_err(store_error)?;
    }
    if asked == Asked::Produce && judged.correct {
        keep_sentence(state, &mut tx, user_id, found.id, &given.value, now).await?;
        ask_check(&mut tx, user_id, found.id, &given, now).await?;
    }
    if let Some(step) = judged.moves_to {
        store::set_step(&mut tx, user_id, found.id, step)
            .await
            .map_err(store_error)?;
        found.step = step;
    }
    let next = if judged.finished {
        store::set_done(&mut tx, user_id, session_id, found.id)
            .await
            .map_err(store_error)?;
        Value::Null
    } else {
        let asked = asked_of(item.revisit, &found);
        item_json(&mut tx, user_id, session_id, &found, asked).await?
    };
    let session_done = store::left(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .is_empty();
    if session_done {
        store::finish_session(&mut tx, user_id, session_id, now)
            .await
            .map_err(store_error)?;
    }
    let result = json!({
        "correct": judged.correct,
        "accepted": judged.accepted,
        "feedback": judged.feedback,
        "next": next,
        "session_done": session_done,
    });
    let answer = Answer {
        op_id: given.op_id,
        session_id,
        card_id: found.id,
        step: asked.as_str(),
        value: &judged.kept,
        correct: judged.correct,
        result: &result,
    };
    store::insert_answer(&mut tx, user_id, &answer, now)
        .await
        .map_err(store_error)?;
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, result))
}

/// `POST /api/v1/collocations/sessions/{session_id}/answers`.
pub async fn answer(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(session_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let session_id = parse_id(&session_id)?;
    let bytes = read_body(body).await?;
    let action = || async { record(&state, user_id, session_id, given(&bytes)?).await };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}
