//! `getStudyPlan` and `saveStudyPlan` (F10-R12). Bands, minutes and dates are never logged.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::Problem;
use serde_json::{Map, Value, json};
use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::reply::Reply;
use crate::app::AppState;
use crate::identity::parse_date;
use crate::identity::profile::{self, LearnerProfile};
use crate::planner::Reason;
use crate::planner::study_plan::{StudyInput, StudyPlan, effective};
use crate::store::{study_plans, zone};

const SESSIONS: std::ops::RangeInclusive<i64> = 1..=14;
const MINUTES: std::ops::RangeInclusive<i64> = 5..=240;

/// The plan in force for the learner on their local day `today`.
pub(crate) async fn plan_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    profile: &LearnerProfile,
    today: Date,
) -> ApiResult<StudyPlan> {
    let saved = study_plans::find(conn, user_id)
        .await
        .map_err(store_error)?;
    let first_study_date = study_plans::first_study_date(conn, user_id)
        .await
        .map_err(store_error)?;
    Ok(effective(&StudyInput {
        saved,
        chosen_sessions: profile.chosen_days.then_some(profile.days_per_week),
        chosen_minutes: profile.chosen_minutes.then_some(profile.minutes_per_day),
        current: profile.current_band,
        target: profile.target_band,
        exam_date: profile.exam_date,
        today,
        first_study_date,
    }))
}

fn plan_json(plan: &StudyPlan) -> Value {
    let list = |reasons: &[Reason]| -> Vec<Value> { reasons.iter().map(Reason::to_json).collect() };
    json!({
        "sessions_per_week": plan.sessions_per_week,
        "minutes": plan.minutes,
        "target_date": plan.target_date.map(|date| date.to_string()),
        "source": plan.source.as_str(),
        "reasons": list(&plan.reasons),
        "warnings": list(&plan.warnings),
    })
}

async fn current(state: &AppState, user_id: Uuid) -> ApiResult<Reply> {
    let now = now_of(state);
    let profile = profile::for_user(state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let today = zone::local_date(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    let plan = plan_of(&mut conn, user_id, &profile, today).await?;
    Ok(Reply::json(StatusCode::OK, plan_json(&plan)))
}

/// `GET /api/v1/study-plan`.
pub async fn get(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    Ok(current(&state, caller.user_id).await?.into_response())
}

struct Save {
    sessions_per_week: i16,
    minutes: i16,
    target_date: Option<Date>,
}

/// A whole number inside `range`.
fn number(
    reader: &mut FieldReader,
    map: &Map<String, Value>,
    field: &str,
    range: &std::ops::RangeInclusive<i64>,
) -> Option<i16> {
    let value = reader.integer(map, field)?;
    let inside = i16::try_from(value).ok().filter(|_| range.contains(&value));
    if inside.is_none() {
        reader.invalid(field);
    }
    inside
}

/// `YYYY-MM-DD` and nothing looser.
fn strict_date(text: &str) -> Option<Date> {
    let shaped = text.len() == 10
        && text.bytes().enumerate().all(|(index, byte)| match index {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    shaped.then(|| parse_date(text)).flatten()
}

fn parse_save(bytes: &[u8]) -> ApiResult<Save> {
    let map = parse_object(bytes, &["sessions_per_week", "minutes", "target_date"])?;
    let mut reader = FieldReader::new();
    let sessions_per_week = number(&mut reader, &map, "sessions_per_week", &SESSIONS);
    let minutes = number(&mut reader, &map, "minutes", &MINUTES);
    let target_date = match map.get("target_date") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let date = value.as_str().and_then(strict_date);
            if date.is_none() {
                reader.invalid("target_date");
            }
            date
        }
    };
    reader.finish()?;
    match (sessions_per_week, minutes) {
        (Some(sessions_per_week), Some(minutes)) => Ok(Save {
            sessions_per_week,
            minutes,
            target_date,
        }),
        _ => Err(ApiError::from(Problem::internal())),
    }
}

async fn store(state: &AppState, user_id: Uuid, save: Save) -> ApiResult<Reply> {
    let now = now_of(state);
    let profile = profile::for_user(state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let today = zone::local_date(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    if save.target_date.is_some_and(|date| date < today) {
        return Err(refused("target_date", "IN_PAST"));
    }
    study_plans::save(
        &mut conn,
        user_id,
        save.sessions_per_week,
        save.minutes,
        save.target_date,
        now,
    )
    .await
    .map_err(store_error)?;
    let plan = plan_of(&mut conn, user_id, &profile, today).await?;
    Ok(Reply::json(StatusCode::OK, plan_json(&plan)))
}

/// `PUT /api/v1/study-plan`.
pub async fn put(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || async {
        let save = parse_save(&bytes)?;
        store(&state, user_id, save).await
    };
    write(&state, user_id, "PUT", uri.path(), &headers, &bytes, action).await
}
