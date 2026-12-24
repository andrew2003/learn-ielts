//! The study session of the day (F10-R02, R05, R07): built by the rules of `planner` from the
//! learner's profile and records on the first call of their local day, then changed by the
//! learner (remove, defer, replace, add, move), paused and resumed. Every query carries the
//! caller's `user_id`. Topics, error codes, reasons and positions are never logged.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem, code};
use serde_json::{Map, Value, json};
use sqlx::PgConnection;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::body::{parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::grammar_today;
use super::grammar_topics::title_json;
use super::idempotent::REPLAYED_HEADER;
use super::reply::Reply;
use super::reviews::done_on;
use super::study_plan;
use crate::app::AppState;
use crate::identity::profile::{self, LearnerProfile};
use crate::level::DEFAULT_LEVEL;
use crate::planner::rules::{
    Carry, GrammarCandidate, GrammarKind, PatternCandidate, PlanInput, PlannedItem, Taken, plan,
};
use crate::planner::shifts::default_minutes;
use crate::planner::{ItemKey, Kind, MAX_ITEMS, Reason, is_error_code};
use crate::store::daily::{
    self, ItemRow, NewSession, Origin, Position, SessionRow, State as ItemState,
};
use crate::store::grammar::{self, MapEntry};
use crate::store::grammar_errors::{self, REPEAT_COUNT, REPEAT_DAYS};
use crate::store::{activity, listening, queue as vocab_store, zone};
use crate::vocab::queue as vocab_queue;
use crate::vocab::schedule::local_date as study_day;

const MAX_POSITION_TEXT: usize = 64;
const REMOVED_ORD_BASE: i32 = 1000;

fn internal() -> ApiError {
    ApiError::from(Problem::internal())
}

pub(super) fn etag_of(version: i32) -> String {
    format!("\"{version}\"")
}

/// `"3"`, `W/"3"` and `3` all mean version 3. Anything else never matches.
pub(super) fn version_from_if_match(raw: &str) -> Option<i32> {
    let text = raw.trim();
    let text = text.strip_prefix("W/").unwrap_or(text);
    text.trim_matches('"').parse().ok()
}

pub(super) fn precondition_failed() -> ApiError {
    ApiError::from(Problem::new(
        StatusCode::PRECONDITION_FAILED,
        code::PRECONDITION_FAILED,
        "The session changed since the ETag.",
    ))
}

// ---------------------------------------------------------------------------------------------
// The day and what the rules read.

struct Day {
    profile: LearnerProfile,
    today: Date,
}

async fn day_of(state: &AppState, user_id: Uuid, now: OffsetDateTime) -> ApiResult<Day> {
    let profile = profile::for_user(state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let today = zone::local_date(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    Ok(Day { profile, today })
}

/// What the planner and the candidates of `add` and `replace` are made from.
struct Gathered {
    day: Day,
    today_items: Vec<crate::grammar::today::Item>,
    patterns: Vec<(Uuid, Option<String>, i64)>,
    input: PlanInput,
}

pub(crate) async fn due_words(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> ApiResult<u32> {
    let active = vocab_store::active_cards(conn, user_id)
        .await
        .map_err(store_error)?;
    let today = study_day(now);
    let history = vocab_store::history(conn, user_id, today)
        .await
        .map_err(store_error)?;
    let (first_days, done) = done_on(today, &history);
    let mut cards = active.cards;
    for card in &mut cards {
        card.first_day = first_days.get(&card.card_id).copied();
    }
    let planned = vocab_queue::plan(&cards, done, None, now);
    Ok(u32::try_from(planned.due_count).unwrap_or(u32::MAX))
}

fn days_between(later: Date, earlier: Date) -> i64 {
    (later - earlier).whole_days().max(0)
}

fn carry_of(row: &ItemRow) -> Carry {
    Carry {
        kind: row.kind,
        topic_code: row.topic_code.clone(),
        pattern_id: row.pattern_id,
        section_id: row.section_id,
        error_code: row.error_code.clone(),
        minutes: u32::try_from(row.minutes).unwrap_or(0),
        reason: row.reason.clone(),
    }
}

async fn gather(state: &AppState, user_id: Uuid, now: OffsetDateTime) -> ApiResult<Gathered> {
    let (today_items, topics, profile) = grammar_today::items_of(state, user_id, now).await?;
    let mut conn = state.pool.acquire().await?;
    let tz = profile.tz.as_str();
    let today = zone::local_date(&mut conn, now, tz)
        .await
        .map_err(store_error)?;
    let from = grammar_errors::window_start(&mut conn, tz, now, REPEAT_DAYS)
        .await
        .map_err(store_error)?;
    let found = daily::open_patterns(&mut conn, user_id, from, now, REPEAT_COUNT)
        .await
        .map_err(store_error)?;
    let patterns: Vec<(Uuid, Option<String>, i64)> = found
        .iter()
        .map(|pattern| {
            let code = is_error_code(&pattern.code).then(|| pattern.code.clone());
            (pattern.pattern_id, code, pattern.count)
        })
        .collect();
    let due = due_words(&mut conn, user_id, now).await?;
    let day_start = zone::day_start(&mut conn, today, tz)
        .await
        .map_err(store_error)?;
    let active = daily::last_activity_before(&mut conn, user_id, day_start)
        .await
        .map_err(store_error)?;
    let days_since_active = match active {
        Some(at) => {
            let day = zone::local_date(&mut conn, at, tz)
                .await
                .map_err(store_error)?;
            Some(days_between(today, day))
        }
        None => None,
    };
    let heard = daily::last_listening(&mut conn, user_id, now)
        .await
        .map_err(store_error)?;
    let listening_days = match heard {
        Some(at) => {
            let day = zone::local_date(&mut conn, at, tz)
                .await
                .map_err(store_error)?;
            Some(days_between(today, day))
        }
        None => None,
    };
    let study_day_index = u32::try_from(
        daily::sessions_before(&mut conn, user_id, today)
            .await
            .map_err(store_error)?,
    )
    .unwrap_or(u32::MAX);
    let deferred: Vec<Carry> = daily::deferred_to(&mut conn, user_id, today)
        .await
        .map_err(store_error)?
        .iter()
        .map(carry_of)
        .collect();
    let minutes = study_plan::plan_of(&mut conn, user_id, &profile, today)
        .await?
        .minutes;
    drop(conn);

    let mut by_map: Vec<&MapEntry> = topics.iter().collect();
    by_map.sort_by_key(|topic| (topic.level, topic.position));
    let easy_topic = by_map
        .iter()
        .find(|topic| topic.available && topic.mastery.is_none())
        .map(|topic| topic.code.clone());
    let exam_in_days = profile
        .exam_date
        .map(|date| (date - today).whole_days())
        .filter(|days| *days >= 0);

    let grammar: Vec<GrammarCandidate> = today_items
        .iter()
        .enumerate()
        .map(|(rank, item)| GrammarCandidate {
            kind: match item.kind {
                crate::grammar::today::Kind::NewLesson => GrammarKind::NewLesson,
                crate::grammar::today::Kind::Review => GrammarKind::Review,
                crate::grammar::today::Kind::RepeatedError => GrammarKind::RepeatedError,
            },
            rank: u32::try_from(rank).unwrap_or(u32::MAX),
            topic_code: item.topic_code.clone(),
            error_code: item.error_code.clone(),
            count: item.count,
        })
        .collect();
    let mut input = PlanInput::new(u32::try_from(minutes).unwrap_or(20));
    input.days_since_active = days_since_active;
    input.study_day_index = study_day_index;
    input.weak_skill = profile.weakest_skill.clone();
    input.listening_days = listening_days;
    input.due_words = due;
    input.grammar = grammar;
    input.patterns = patterns
        .iter()
        .map(|(pattern_id, error_code, count)| PatternCandidate {
            pattern_id: *pattern_id,
            error_code: error_code.clone(),
            count: *count,
        })
        .collect();
    input.deferred = deferred;
    input.easy_topic = easy_topic;
    input.exam_in_days = exam_in_days;
    Ok(Gathered {
        day: Day { profile, today },
        today_items,
        patterns,
        input,
    })
}

// ---------------------------------------------------------------------------------------------
// Making and showing the session.

fn row_of(item: &PlannedItem, ord: usize, item_id: Uuid) -> ItemRow {
    ItemRow {
        item_id,
        ord: i32::try_from(ord).unwrap_or(i32::MAX),
        kind: item.kind,
        topic_code: item.topic_code.clone(),
        section_id: item.section_id,
        pattern_id: item.pattern_id,
        error_code: item.error_code.clone(),
        minutes: i32::try_from(item.minutes).unwrap_or(0),
        reason: item.reason.clone(),
        state: ItemState::Pending,
        position: None,
        origin: Origin::Rules,
        deferred_to: None,
    }
}

/// The minutes and the state the rows add up to.
fn summarize(items: &[ItemRow]) -> (i32, &'static str) {
    let live: Vec<&ItemRow> = items
        .iter()
        .filter(|item| item.state != ItemState::Removed)
        .collect();
    let minutes = live.iter().map(|item| item.minutes).sum();
    let state = if live.is_empty() {
        if items.is_empty() { "planned" } else { "done" }
    } else if live.iter().all(|item| item.state == ItemState::Done) {
        "done"
    } else if live.iter().any(|item| item.state != ItemState::Pending) {
        "in_progress"
    } else {
        "planned"
    };
    (minutes, state)
}

/// Makes the session of the day inside this transaction, unless another call made it first.
async fn insert_fresh(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: Uuid,
    gathered: &Gathered,
    now: OffsetDateTime,
) -> ApiResult<bool> {
    let planned = plan(&gathered.input);
    let session_id = state.ids.next_id();
    let new = NewSession {
        session_id,
        user_id,
        study_date: gathered.day.today,
        tz: &gathered.day.profile.tz,
        light: planned.light,
    };
    if !daily::insert_session(conn, &new, now)
        .await
        .map_err(store_error)?
    {
        return Ok(false);
    }
    let rows: Vec<ItemRow> = planned
        .items
        .iter()
        .enumerate()
        .map(|(ord, item)| row_of(item, ord, state.ids.next_id()))
        .collect();
    for row in &rows {
        daily::put_item(conn, user_id, session_id, row, now)
            .await
            .map_err(store_error)?;
    }
    let (minutes, session_state) = summarize(&rows);
    daily::save_summary(conn, session_id, minutes, session_state, None, false, now)
        .await
        .map_err(store_error)?;
    Ok(true)
}

/// The session of the learner's day; made now when it is the first call of the day.
async fn ensure_today(
    state: &AppState,
    user_id: Uuid,
    now: OffsetDateTime,
    day: &Day,
) -> ApiResult<SessionRow> {
    let mut conn = state.pool.acquire().await?;
    if let Some(found) = daily::session_for_day(&mut conn, user_id, day.today)
        .await
        .map_err(store_error)?
    {
        return Ok(found);
    }
    drop(conn);
    let gathered = gather(state, user_id, now).await?;
    let mut tx = state.pool.begin().await?;
    insert_fresh(state, &mut tx, user_id, &gathered, now).await?;
    tx.commit().await?;
    let mut conn = state.pool.acquire().await?;
    daily::session_for_day(&mut conn, user_id, gathered.day.today)
        .await
        .map_err(store_error)?
        .ok_or_else(internal)
}

fn position_json(item: &ItemRow) -> Value {
    match (&item.position, item.state) {
        (Some(position), ItemState::InProgress | ItemState::Paused) => position.to_json(),
        _ => Value::Null,
    }
}

fn item_json(item: &ItemRow, topics: &[MapEntry]) -> Value {
    let title = item
        .topic_code
        .as_ref()
        .and_then(|code| topics.iter().find(|topic| &topic.code == code))
        .map_or(Value::Null, title_json);
    json!({
        "item_id": item.item_id,
        "kind": item.kind.as_str(),
        "title": title,
        "minutes": item.minutes,
        "reason": item.reason.to_json(),
        "state": item.state.as_str(),
        "position": position_json(item),
        "target": {
            "topic_code": item.topic_code,
            "section_id": item.section_id,
            "pattern_id": item.pattern_id,
        },
    })
}

/// The `DailySession` of a stored session, with its `ETag`.
async fn render(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    profile: &LearnerProfile,
    now: OffsetDateTime,
    status: StatusCode,
) -> ApiResult<Reply> {
    let mut conn = state.pool.acquire().await?;
    let session = daily::session_by_id(&mut conn, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let rows = daily::items(&mut conn, user_id, session_id)
        .await
        .map_err(store_error)?;
    let topics = grammar::topic_map(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let today = zone::local_date(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    let week_start = zone::week_start(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    let due = due_words(&mut conn, user_id, now).await?;
    drop(conn);
    let seconds = activity::study_seconds(&state.pool, user_id, week_start, now)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "cannot add up the study time");
            internal()
        })?;
    let exam_in_days = profile
        .exam_date
        .map(|date| (date - today).whole_days())
        .filter(|days| *days >= 0);
    let items: Vec<Value> = rows
        .iter()
        .filter(|item| item.state != ItemState::Removed)
        .map(|item| item_json(item, &topics))
        .collect();
    let body = json!({
        "date": session.study_date.to_string(),
        "state": session.state,
        "minutes_planned": session.minutes_planned,
        "light": session.light,
        "items": items,
        "minutes_this_week": seconds / 60,
        "due_words": due,
        "exam_in_days": exam_in_days,
    });
    Ok(Reply::json(status, body).with_header(header::ETAG, &etag_of(session.version)))
}

/// `GET /api/v1/daily-session`.
pub async fn get(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let now = now_of(&state);
    let day = day_of(&state, user_id, now).await?;
    let session = ensure_today(&state, user_id, now, &day).await?;
    let reply = render(
        &state,
        user_id,
        session.session_id,
        &day.profile,
        now,
        StatusCode::OK,
    )
    .await?;
    Ok(reply.into_response())
}

/// A replayed answer keeps the stored body; its `ETag` is the current one.
async fn with_current_etag(state: &AppState, user_id: Uuid, mut response: Response) -> Response {
    if !response.headers().contains_key(REPLAYED_HEADER) {
        return response;
    }
    let version = match state.pool.acquire().await {
        Ok(mut conn) => daily::newest_version(&mut conn, user_id)
            .await
            .ok()
            .flatten(),
        Err(_) => None,
    };
    if let Some(version) = version
        && let Ok(value) = header::HeaderValue::from_str(&etag_of(version))
    {
        response.headers_mut().insert(header::ETAG, value);
    }
    response
}

// ---------------------------------------------------------------------------------------------
// Changing the session: ops.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Remove(Uuid),
    Defer(Uuid),
    Replace(Uuid, Kind),
    Add(Kind, Option<u32>),
    Move(Uuid, usize),
}

fn field(index: usize, name: &str) -> String {
    format!("ops[{index}].{name}")
}

fn read_item_id(
    map: &Map<String, Value>,
    index: usize,
    errors: &mut Vec<FieldError>,
) -> Option<Uuid> {
    match map.get("item_id") {
        None => {
            errors.push(FieldError::new(&field(index, "item_id"), "REQUIRED"));
            None
        }
        Some(value) => {
            let id = value.as_str().and_then(|text| Uuid::parse_str(text).ok());
            if id.is_none() {
                errors.push(FieldError::new(&field(index, "item_id"), "INVALID"));
            }
            id
        }
    }
}

fn read_kind(map: &Map<String, Value>, index: usize, errors: &mut Vec<FieldError>) -> Option<Kind> {
    match map.get("kind") {
        None => {
            errors.push(FieldError::new(&field(index, "kind"), "REQUIRED"));
            None
        }
        Some(value) => {
            let kind = value.as_str().and_then(Kind::parse);
            if kind.is_none() {
                errors.push(FieldError::new(&field(index, "kind"), "INVALID"));
            }
            kind
        }
    }
}

fn read_op(item: &Value, index: usize, errors: &mut Vec<FieldError>) -> Option<Op> {
    let Some(map) = item.as_object() else {
        errors.push(FieldError::new(&format!("ops[{index}]"), "INVALID"));
        return None;
    };
    let name = map.get("op").and_then(Value::as_str);
    let allowed: &[&str] = match name {
        Some("remove" | "defer") => &["op", "item_id"],
        Some("replace") => &["op", "item_id", "kind"],
        Some("add") => &["op", "kind", "minutes"],
        Some("move") => &["op", "item_id", "to_index"],
        _ => {
            errors.push(FieldError::new(&field(index, "op"), "INVALID"));
            return None;
        }
    };
    let before = errors.len();
    for key in map.keys().filter(|key| !allowed.contains(&key.as_str())) {
        errors.push(FieldError::new(&field(index, key), "UNKNOWN_FIELD"));
    }
    let op = match name {
        Some("remove") => read_item_id(map, index, errors).map(Op::Remove),
        Some("defer") => read_item_id(map, index, errors).map(Op::Defer),
        Some("replace") => {
            let id = read_item_id(map, index, errors);
            let kind = read_kind(map, index, errors);
            id.zip(kind).map(|(id, kind)| Op::Replace(id, kind))
        }
        Some("add") => {
            let kind = read_kind(map, index, errors);
            let minutes = match map.get("minutes") {
                None | Some(Value::Null) => Some(None),
                Some(value) => {
                    let minutes = value
                        .as_u64()
                        .filter(|minutes| (1..=240).contains(minutes))
                        .and_then(|minutes| u32::try_from(minutes).ok());
                    if minutes.is_none() {
                        errors.push(FieldError::new(&field(index, "minutes"), "INVALID"));
                    }
                    minutes.map(Some)
                }
            };
            kind.zip(minutes)
                .map(|(kind, minutes)| Op::Add(kind, minutes))
        }
        _ => {
            let id = read_item_id(map, index, errors);
            let to = match map.get("to_index") {
                None => {
                    errors.push(FieldError::new(&field(index, "to_index"), "REQUIRED"));
                    None
                }
                Some(value) => {
                    let to = value.as_u64().and_then(|to| usize::try_from(to).ok());
                    if to.is_none() {
                        errors.push(FieldError::new(&field(index, "to_index"), "INVALID"));
                    }
                    to
                }
            };
            id.zip(to).map(|(id, to)| Op::Move(id, to))
        }
    };
    if errors.len() > before { None } else { op }
}

fn parse_ops(bytes: &[u8]) -> ApiResult<Vec<Op>> {
    let map = parse_object(bytes, &["ops"])?;
    let list = match map.get("ops") {
        None => return Err(refused("ops", "REQUIRED")),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(refused("ops", "INVALID")),
    };
    if list.is_empty() || list.len() > MAX_ITEMS {
        return Err(refused("ops", "INVALID"));
    }
    let mut errors = Vec::new();
    let ops: Vec<Op> = list
        .iter()
        .enumerate()
        .filter_map(|(index, item)| read_op(item, index, &mut errors))
        .collect();
    if errors.is_empty() {
        Ok(ops)
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

/// What `add` and `replace` may put in the session, in the order they are offered.
#[derive(Default)]
struct Candidates {
    lessons: Vec<(String, Option<String>)>,
    reviews: Vec<String>,
    patterns: Vec<(Uuid, Option<String>)>,
    sections: Vec<Uuid>,
    words_due: bool,
}

struct Target {
    topic_code: Option<String>,
    section_id: Option<Uuid>,
    pattern_id: Option<Uuid>,
    error_code: Option<String>,
}

impl Target {
    fn none() -> Self {
        Self {
            topic_code: None,
            section_id: None,
            pattern_id: None,
            error_code: None,
        }
    }
}

/// The first candidate of this kind that is not already in the session (as a thing, or by its
/// error code).
fn candidate_for(kind: Kind, candidates: &Candidates, live: &[&ItemRow]) -> Option<Target> {
    let has = |key: &ItemKey| live.iter().any(|item| &item_key(item) == key);
    let code_used = |code: &Option<String>| {
        code.as_ref().is_some_and(|code| {
            live.iter()
                .any(|item| item.error_code.as_ref() == Some(code))
        })
    };
    let key = |topic: Option<&String>, pattern: Option<Uuid>, section: Option<Uuid>| ItemKey {
        kind,
        topic_code: topic.cloned(),
        pattern_id: pattern,
        section_id: section,
    };
    match kind {
        Kind::VocabReview => {
            (candidates.words_due && !has(&key(None, None, None))).then(Target::none)
        }
        Kind::ListeningGuided => (!has(&key(None, None, None))).then(Target::none),
        Kind::GrammarLesson => candidates
            .lessons
            .iter()
            .find(|(topic, code)| !has(&key(Some(topic), None, None)) && !code_used(code))
            .map(|(topic, code)| Target {
                topic_code: Some(topic.clone()),
                error_code: code.clone(),
                ..Target::none()
            }),
        Kind::GrammarReview => candidates
            .reviews
            .iter()
            .find(|topic| !has(&key(Some(topic), None, None)))
            .map(|topic| Target {
                topic_code: Some(topic.clone()),
                ..Target::none()
            }),
        Kind::ErrorFix => candidates
            .patterns
            .iter()
            .find(|(pattern, code)| !has(&key(None, Some(*pattern), None)) && !code_used(code))
            .map(|(pattern, code)| Target {
                pattern_id: Some(*pattern),
                error_code: code.clone(),
                ..Target::none()
            }),
        Kind::ListeningExercise => candidates
            .sections
            .iter()
            .find(|section| !has(&key(None, None, Some(**section))))
            .map(|section| Target {
                section_id: Some(*section),
                ..Target::none()
            }),
    }
}

fn item_key(item: &ItemRow) -> ItemKey {
    ItemKey {
        kind: item.kind,
        topic_code: item.topic_code.clone(),
        pattern_id: item.pattern_id,
        section_id: item.section_id,
    }
}

async fn candidates_of(
    state: &AppState,
    user_id: Uuid,
    now: OffsetDateTime,
    kinds: &[Kind],
) -> ApiResult<Candidates> {
    let gathered = gather(state, user_id, now).await?;
    let mut found = Candidates {
        words_due: gathered.input.due_words > 0,
        patterns: gathered
            .patterns
            .iter()
            .map(|(id, code, _)| (*id, code.clone()))
            .collect(),
        ..Candidates::default()
    };
    for item in &gathered.today_items {
        match item.kind {
            crate::grammar::today::Kind::Review => found.reviews.push(item.topic_code.clone()),
            _ => found
                .lessons
                .push((item.topic_code.clone(), item.error_code.clone())),
        }
    }
    if kinds.contains(&Kind::ListeningExercise) {
        let mut conn = state.pool.acquire().await?;
        let level = listening::level_of(&mut conn, user_id)
            .await
            .map_err(store_error)?
            .map_or(DEFAULT_LEVEL, |stored| stored.level);
        drop(conn);
        if let Ok(list) = state.content.candidates(user_id, level, 5).await {
            found.sections = list.iter().map(|lesson| lesson.section_id).collect();
        }
    }
    Ok(found)
}

fn live_of(rows: &[ItemRow]) -> Vec<&ItemRow> {
    rows.iter()
        .filter(|item| item.state != ItemState::Removed)
        .collect()
}

fn minutes_of<'a>(rows: impl Iterator<Item = &'a ItemRow>) -> u32 {
    u32::try_from(rows.map(|item| item.minutes).sum::<i32>()).unwrap_or(0)
}

fn position_of(rows: &[ItemRow], id: Uuid) -> Option<usize> {
    rows.iter()
        .position(|item| item.item_id == id && item.state != ItemState::Removed)
}

fn nothing_to_add(index: usize) -> ApiError {
    refused(&format!("ops[{index}]"), "NOTHING_TO_ADD")
}

/// Applies the ops in order to the rows in memory.
fn apply_ops(
    state: &AppState,
    rows: &mut Vec<ItemRow>,
    ops: &[Op],
    candidates: &Candidates,
    tomorrow: Date,
) -> ApiResult<()> {
    for (index, op) in ops.iter().enumerate() {
        match *op {
            Op::Remove(id) | Op::Defer(id) => {
                let at = position_of(rows, id).ok_or_else(ApiError::not_found)?;
                let deferring = matches!(op, Op::Defer(_));
                if deferring && rows[at].state == ItemState::Done {
                    return Err(refused(&field(index, "item_id"), "ALREADY_DONE"));
                }
                rows[at].state = ItemState::Removed;
                rows[at].position = None;
                rows[at].deferred_to = deferring.then_some(tomorrow);
            }
            Op::Replace(id, kind) => {
                let at = position_of(rows, id).ok_or_else(ApiError::not_found)?;
                if rows[at].state != ItemState::Pending {
                    return Err(refused(&field(index, "item_id"), "ITEM_STARTED"));
                }
                let target = candidate_for(kind, candidates, &live_of(rows))
                    .ok_or_else(|| nothing_to_add(index))?;
                let row = &mut rows[at];
                row.kind = kind;
                row.topic_code = target.topic_code;
                row.section_id = target.section_id;
                row.pattern_id = target.pattern_id;
                row.error_code = target.error_code;
                row.minutes = i32::try_from(default_minutes(kind)).unwrap_or(0);
                row.reason = Reason::added_by_you();
                row.origin = Origin::User;
            }
            Op::Add(kind, minutes) => {
                if live_of(rows).len() >= MAX_ITEMS {
                    return Err(refused(&format!("ops[{index}]"), "TOO_MANY_ITEMS"));
                }
                let target = candidate_for(kind, candidates, &live_of(rows))
                    .ok_or_else(|| nothing_to_add(index))?;
                rows.push(ItemRow {
                    item_id: state.ids.next_id(),
                    ord: i32::try_from(rows.len()).unwrap_or(i32::MAX),
                    kind,
                    topic_code: target.topic_code,
                    section_id: target.section_id,
                    pattern_id: target.pattern_id,
                    error_code: target.error_code,
                    minutes: i32::try_from(minutes.unwrap_or_else(|| default_minutes(kind)))
                        .unwrap_or(0),
                    reason: Reason::added_by_you(),
                    state: ItemState::Pending,
                    position: None,
                    origin: Origin::User,
                    deferred_to: None,
                });
            }
            Op::Move(id, to) => {
                let at = position_of(rows, id).ok_or_else(ApiError::not_found)?;
                let moved = rows.remove(at);
                let live_count = live_of(rows).len();
                let to = to.min(live_count);
                // The place among the rows: before the live row that is now at `to`.
                let mut seen = 0;
                let mut place = rows.len();
                for (position, row) in rows.iter().enumerate() {
                    if row.state == ItemState::Removed {
                        continue;
                    }
                    if seen == to {
                        place = position;
                        break;
                    }
                    seen += 1;
                }
                rows.insert(place, moved);
            }
        }
    }
    Ok(())
}

/// Numbers the live rows from 0 and puts the removed ones behind them.
fn renumber(rows: &mut [ItemRow]) {
    let mut live = 0;
    let mut gone = REMOVED_ORD_BASE;
    for row in rows.iter_mut() {
        if row.state == ItemState::Removed {
            row.ord = gone;
            gone += 1;
        } else {
            row.ord = live;
            live += 1;
        }
    }
}

async fn save_rows(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    rows: &[ItemRow],
    light: Option<bool>,
    now: OffsetDateTime,
) -> ApiResult<()> {
    for row in rows {
        daily::put_item(conn, user_id, session_id, row, now)
            .await
            .map_err(store_error)?;
    }
    let (minutes, session_state) = summarize(rows);
    daily::save_summary(conn, session_id, minutes, session_state, light, true, now)
        .await
        .map_err(store_error)?;
    Ok(())
}

async fn update(
    state: &AppState,
    user_id: Uuid,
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
    let ops = parse_ops(bytes)?;
    let now = now_of(state);
    let day = day_of(state, user_id, now).await?;
    let kinds: Vec<Kind> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Add(kind, _) | Op::Replace(_, kind) => Some(*kind),
            _ => None,
        })
        .collect();
    let candidates = if kinds.is_empty() {
        Candidates::default()
    } else {
        candidates_of(state, user_id, now, &kinds).await?
    };
    let tomorrow = day.today.saturating_add(Duration::days(1));
    let mut tx = state.pool.begin().await?;
    let session = daily::lock_day(&mut tx, user_id, day.today)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    if expected != Some(session.version) {
        return Err(precondition_failed());
    }
    let mut rows = daily::items(&mut tx, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    apply_ops(state, &mut rows, &ops, &candidates, tomorrow)?;
    renumber(&mut rows);
    save_rows(&mut tx, user_id, session.session_id, &rows, None, now).await?;
    tx.commit().await?;
    render(
        state,
        user_id,
        session.session_id,
        &day.profile,
        now,
        StatusCode::OK,
    )
    .await
}

/// `PATCH /api/v1/daily-session`.
pub async fn patch(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || async { update(&state, user_id, &headers, &bytes).await };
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

// ---------------------------------------------------------------------------------------------
// Progress.

struct Progress {
    state: ItemState,
    position: Option<Position>,
}

fn read_position(value: &Value, errors: &mut Vec<FieldError>) -> Option<Position> {
    let Some(map) = value.as_object() else {
        errors.push(FieldError::new("position", "INVALID"));
        return None;
    };
    for key in map
        .keys()
        .filter(|key| !["step", "index", "ref_id"].contains(&key.as_str()))
    {
        errors.push(FieldError::new(&format!("position.{key}"), "UNKNOWN_FIELD"));
    }
    let step = match map.get("step") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.chars().count() <= MAX_POSITION_TEXT => {
            Some(text.clone())
        }
        Some(_) => {
            errors.push(FieldError::new("position.step", "INVALID"));
            None
        }
    };
    let index = match map.get("index") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64().filter(|index| *index >= 0) {
            Some(index) => Some(index),
            None => {
                errors.push(FieldError::new("position.index", "INVALID"));
                None
            }
        },
    };
    let ref_id = match map.get("ref_id") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_str().and_then(|text| Uuid::parse_str(text).ok()) {
            Some(id) => Some(id),
            None => {
                errors.push(FieldError::new("position.ref_id", "INVALID"));
                None
            }
        },
    };
    Some(Position {
        step,
        index,
        ref_id,
    })
}

fn parse_progress(bytes: &[u8]) -> ApiResult<Progress> {
    let map = parse_object(bytes, &["state", "position"])?;
    let item_state = match map.get("state") {
        None => return Err(refused("state", "REQUIRED")),
        Some(value) => match value.as_str().and_then(ItemState::parse) {
            Some(state @ (ItemState::InProgress | ItemState::Paused | ItemState::Done)) => state,
            _ => return Err(refused("state", "INVALID")),
        },
    };
    let mut errors = Vec::new();
    let position = match map.get("position") {
        None | Some(Value::Null) => None,
        Some(value) => read_position(value, &mut errors),
    };
    if errors.is_empty() {
        Ok(Progress {
            state: item_state,
            position,
        })
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

async fn save_progress(
    state: &AppState,
    user_id: Uuid,
    item_id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let progress = parse_progress(bytes)?;
    let now = now_of(state);
    let day = day_of(state, user_id, now).await?;
    let mut tx = state.pool.begin().await?;
    let session_id = daily::session_of_item(&mut tx, user_id, item_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let session = daily::lock_session(&mut tx, user_id, session_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let mut rows = daily::items(&mut tx, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    let at = position_of(&rows, item_id).ok_or_else(ApiError::not_found)?;
    if rows[at].state == ItemState::Done && progress.state != ItemState::Done {
        return Err(refused("state", "ALREADY_DONE"));
    }
    if progress.state == ItemState::InProgress {
        for (index, row) in rows.iter_mut().enumerate() {
            if index != at && row.state == ItemState::InProgress {
                row.state = ItemState::Paused;
            }
        }
    }
    let item = &mut rows[at];
    item.state = progress.state;
    if progress.state == ItemState::Done {
        item.position = None;
    } else if progress.position.is_some() {
        item.position = progress.position;
    }
    save_rows(&mut tx, user_id, session.session_id, &rows, None, now).await?;
    tx.commit().await?;
    render(
        state,
        user_id,
        session.session_id,
        &day.profile,
        now,
        StatusCode::OK,
    )
    .await
}

/// `POST /api/v1/daily-session/items/{item_id}/progress`.
pub async fn progress(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(item_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let item_id = parse_id(&item_id)?;
    let bytes = read_body(body).await?;
    let action = || async { save_progress(&state, user_id, item_id, &bytes).await };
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

// ---------------------------------------------------------------------------------------------
// Rebuild.

fn parse_rebuild(bytes: &[u8]) -> ApiResult<Option<u32>> {
    let map = parse_object(bytes, &["minutes"])?;
    match map.get("minutes") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|minutes| (5..=240).contains(minutes))
            .and_then(|minutes| u32::try_from(minutes).ok())
            .map(Some)
            .ok_or_else(|| refused("minutes", "INVALID")),
    }
}

async fn rebuild_now(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let minutes = parse_rebuild(bytes)?;
    let now = now_of(state);
    let mut gathered = gather(state, user_id, now).await?;
    if let Some(minutes) = minutes {
        gathered.input.minutes = minutes;
    }
    let mut tx = state.pool.begin().await?;
    let found = daily::lock_day(&mut tx, user_id, gathered.day.today)
        .await
        .map_err(store_error)?;
    let session_id = match found {
        None => {
            insert_fresh(state, &mut tx, user_id, &gathered, now).await?;
            daily::lock_day(&mut tx, user_id, gathered.day.today)
                .await
                .map_err(store_error)?
                .ok_or_else(internal)?
                .session_id
        }
        Some(session) => {
            let mut rows = daily::items(&mut tx, user_id, session.session_id)
                .await
                .map_err(store_error)?;
            let replaced: Vec<Uuid> = rows
                .iter()
                .filter(|item| item.state == ItemState::Pending && item.origin == Origin::Rules)
                .map(|item| item.item_id)
                .collect();
            rows.retain(|item| !replaced.contains(&item.item_id));
            let live = live_of(&rows);
            gathered.input.taken = rows
                .iter()
                .map(|item| Taken {
                    key: item_key(item),
                    error_code: item.error_code.clone(),
                })
                .collect();
            gathered.input.reserved_minutes = minutes_of(live.iter().copied());
            gathered.input.reserved_review_minutes =
                minutes_of(live.iter().copied().filter(|item| item.kind.is_review()));
            gathered.input.easy_item_kept = live
                .iter()
                .any(|item| !item.kind.is_review() && item.reason.code == "LIGHT_AFTER_BREAK");
            gathered.input.free_slots = MAX_ITEMS.saturating_sub(live.len());
            let planned = plan(&gathered.input);
            daily::drop_items(&mut tx, user_id, session.session_id, &replaced)
                .await
                .map_err(store_error)?;
            for item in &planned.items {
                rows.push(row_of(item, rows.len(), state.ids.next_id()));
            }
            renumber(&mut rows);
            save_rows(
                &mut tx,
                user_id,
                session.session_id,
                &rows,
                Some(planned.light),
                now,
            )
            .await?;
            session.session_id
        }
    };
    tx.commit().await?;
    render(
        state,
        user_id,
        session_id,
        &gathered.day.profile,
        now,
        StatusCode::OK,
    )
    .await
}

/// `POST /api/v1/daily-session/rebuild`.
pub async fn rebuild(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || async { rebuild_now(&state, user_id, &bytes).await };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f10_r02_if_match_reads_the_forms_of_an_etag() {
        assert_eq!(version_from_if_match("\"3\""), Some(3));
        assert_eq!(version_from_if_match("W/\"3\""), Some(3));
        assert_eq!(version_from_if_match("3"), Some(3));
        assert_eq!(version_from_if_match("\"x\""), None);
        assert_eq!(etag_of(4), "\"4\"");
    }

    #[test]
    fn f10_r02_ops_are_read_field_by_field() {
        let id = Uuid::now_v7();
        let body = json!({"ops": [
            {"op": "remove", "item_id": id},
            {"op": "add", "kind": "listening_guided", "minutes": 15},
            {"op": "move", "item_id": id, "to_index": 0},
            {"op": "replace", "item_id": id, "kind": "grammar_lesson"},
            {"op": "defer", "item_id": id},
        ]});
        let ops = parse_ops(body.to_string().as_bytes()).unwrap();
        assert_eq!(ops.len(), 5);
        assert_eq!(ops[1], Op::Add(Kind::ListeningGuided, Some(15)));
        for bad in [
            json!({"ops": []}),
            json!({"ops": [{"op": "fly"}]}),
            json!({"ops": [{"op": "add", "kind": "nonsense"}]}),
            json!({"ops": [{"op": "add", "kind": "error_fix", "minutes": 0}]}),
            json!({"ops": [{"op": "move", "item_id": id, "to_index": -1}]}),
            json!({"ops": [{"op": "remove", "item_id": "x"}]}),
            json!({"ops": [{"op": "remove", "item_id": id, "extra": 1}]}),
            json!({"ops": "no"}),
        ] {
            let error = parse_ops(bad.to_string().as_bytes()).err().unwrap();
            assert_eq!(error.status(), 422, "{bad}");
        }
    }

    #[test]
    fn f10_r07_a_position_is_short_and_closed() {
        let ok = parse_progress(br#"{"state":"paused","position":{"step":"practice","index":3}}"#);
        assert_eq!(ok.unwrap().position.unwrap().index, Some(3));
        let long = format!(
            r#"{{"state":"paused","position":{{"step":"{}"}}}}"#,
            "x".repeat(65)
        );
        for bad in [
            r#"{"state":"pending"}"#,
            r#"{"state":"paused","position":{"index":-1}}"#,
            r#"{"state":"paused","position":{"other":1}}"#,
            r#"{"state":"paused","position":{"ref_id":"x"}}"#,
            long.as_str(),
        ] {
            assert_eq!(
                parse_progress(bad.as_bytes()).err().map(|e| e.status()),
                Some(422),
                "{bad}"
            );
        }
    }

    #[test]
    fn f10_r02_the_state_of_a_session_follows_its_live_items() {
        let item = |state| ItemRow {
            item_id: Uuid::now_v7(),
            ord: 0,
            kind: Kind::ListeningGuided,
            topic_code: None,
            section_id: None,
            pattern_id: None,
            error_code: None,
            minutes: 10,
            reason: Reason::added_by_you(),
            state,
            position: None,
            origin: Origin::Rules,
            deferred_to: None,
        };
        assert_eq!(summarize(&[]), (0, "planned"));
        assert_eq!(summarize(&[item(ItemState::Pending)]), (10, "planned"));
        assert_eq!(
            summarize(&[item(ItemState::Pending), item(ItemState::Paused)]),
            (20, "in_progress")
        );
        assert_eq!(
            summarize(&[item(ItemState::Done), item(ItemState::Removed)]),
            (10, "done")
        );
        assert_eq!(summarize(&[item(ItemState::Removed)]), (0, "done"));
    }
}
