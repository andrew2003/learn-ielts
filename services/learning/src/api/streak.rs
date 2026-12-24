//! `getStreak` (F15-R01): the streak from the study days. Protections and make-up days are not
//! given yet: two protections are always left and nothing is to be made up.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use super::caller::UserCaller;
use super::error::ApiResult;
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::reply::Reply;
use crate::app::AppState;
use crate::identity::profile;
use crate::store::study_days;
use crate::study::{self, COUNTED_SECONDS};

const PROTECTIONS: u8 = 2;

/// `GET /api/v1/streak`.
pub async fn get(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let now = now_of(&state);
    let profile = profile::for_user(&state, user_id, now).await;
    let learner = study::up_to_date(&state, user_id, &profile, now).await?;
    let mut conn = state.pool.acquire().await?;
    let counted = study::counted_days(&mut conn, user_id).await?;
    let today = study_days::day(&mut conn, user_id, learner.today)
        .await
        .map_err(store_error)?;
    let found = study::streak::streak(&counted, learner.today, now);
    let (seconds, goal_minutes, goal_met) = match today {
        Some((seconds, goal)) => (seconds, goal.minutes, goal.met_at.is_some()),
        None => (0, learner.goal_minutes, false),
    };
    let days: Vec<Value> = found
        .days
        .iter()
        .map(|(date, day)| json!({"date": date.to_string(), "state": day.as_str()}))
        .collect();
    let body = json!({
        "current": found.current,
        "longest": found.longest,
        "today": {
            "minutes": seconds / 60,
            "counted": seconds >= COUNTED_SECONDS,
            "goal_minutes": goal_minutes,
            "goal_met": goal_met,
        },
        "protects_left": PROTECTIONS,
        "makeup": null,
        "days": days,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
