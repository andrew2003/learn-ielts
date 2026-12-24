//! The progress screens: overview, one skill, grammar (F12) and the learner's own word cards
//! (F07-R13). Scores, counts and dates only: no answer, word or meaning, so they stay open during
//! an exam.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::taxonomy::Skill;
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::body::{field_error, query_pairs};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_topics::title_json;
use super::reply::Reply;
use super::study_plan::plan_of;
use crate::app::AppState;
use crate::grammar::Mastery;
use crate::identity::profile;
use crate::level::{DEFAULT_LEVEL, MAX_LEVEL};
use crate::planner::Reason;
use crate::progress::{band, view};
use crate::store::attempt_progress::{self, Row};
use crate::store::{daily, grammar, listening, progress as words_store, study_days, zone};
use crate::vocab::progress::{RETENTION_DAYS, statistics};
use crate::vocab::schedule::local_date;

const OVERALL_REASON: &str = "NEEDS_FOUR_SKILLS";
const NOT_STARTED: &str = "not_started";
const MAX_TOPICS: usize = 200;

pub async fn vocab(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let now = state.clock.now();
    let since = local_date(now) - Duration::days(RETENTION_DAYS - 1);
    let mut conn = state.pool.acquire().await?;
    let words = words_store::words(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let counted = words_store::counted(&mut conn, user_id, since)
        .await
        .map_err(store_error)?;
    let body = statistics(&words, &counted, now);
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `GET /api/v1/progress/overview`
pub async fn overview(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let now = state.clock.now();
    let profile = profile::for_user(&state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let today = zone::local_date(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    let rows = attempt_progress::of_skill(&mut conn, user_id, "listening", &profile.tz).await?;
    let points = band::points(&view::attempts_of(&rows), now);
    let self_band = profile.current_band.listening.map(f64::from);
    let estimate = band::estimate(&points, self_band);
    let bands: Vec<Value> = [
        ("listening", Some(&estimate)),
        ("reading", None),
        ("writing", None),
        ("speaking", None),
    ]
    .into_iter()
    .map(|(skill, estimate)| view::skill_band(skill, estimate))
    .collect();
    let plan = plan_of(&mut conn, user_id, &profile, today).await?;
    let goal_minutes = plan.minutes * plan.sessions_per_week;
    let (week, month) = study_time(&mut conn, user_id, today, goal_minutes).await?;
    let next_action = next_action(&mut conn, user_id, today).await?;
    let body = json!({
        "bands": bands,
        "overall": Value::Null,
        "overall_reason": OVERALL_REASON,
        "target_band": profile.target_band.overall.or(profile.target_band.listening),
        "exam_in_days": profile
            .exam_date
            .map(|date| (date - today).whole_days())
            .filter(|days| *days >= 0),
        "week": week,
        "month": month,
        "next_action": next_action,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// The minutes of this week, day by day, and the days of this month with study.
async fn study_time(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    today: Date,
    goal_minutes: i32,
) -> ApiResult<(Value, Vec<Value>)> {
    let week = view::week_of(today);
    let month_start = today.replace_day(1).unwrap_or(today);
    let found = study_days::between(conn, user_id, week[0].min(month_start), week[6].max(today))
        .await
        .map_err(store_error)?;
    let minutes_of = |day: Date| {
        found
            .iter()
            .find(|row| row.day == day)
            .map_or(0, |row| row.seconds / 60)
    };
    let days: Vec<Value> = week
        .iter()
        .map(|day| json!({"date": day.to_string(), "minutes": minutes_of(*day)}))
        .collect();
    let total: i32 = week.iter().map(|day| minutes_of(*day)).sum();
    let month = found
        .iter()
        .filter(|row| row.day >= month_start && row.day <= today && row.seconds > 0)
        .map(|row| {
            json!({
                "date": row.day.to_string(),
                "minutes": row.seconds / 60,
                "goal_met": row.goal_met,
            })
        })
        .collect();
    let week = json!({
        "minutes": total,
        "goal_minutes": goal_minutes,
        "days": days,
    });
    Ok((week, month))
}

/// The first item of today's plan that is still open. Reading it plans nothing.
async fn next_action(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    today: Date,
) -> ApiResult<Value> {
    let Some(session) = daily::session_for_day(conn, user_id, today)
        .await
        .map_err(store_error)?
    else {
        return Ok(Value::Null);
    };
    let items = daily::items(conn, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    Ok(items
        .iter()
        .find(|item| !matches!(item.state, daily::State::Done | daily::State::Removed))
        .map_or(
            Value::Null,
            |item| json!({"kind": item.kind.as_str(), "reason": item.reason.to_json()}),
        ))
}

/// `range`: how many days back, `None` for all. Absent means ninety days.
fn days_of_range(uri: &Uri) -> ApiResult<Option<i64>> {
    let mut range = None;
    for (name, value) in query_pairs(uri) {
        if name == "range" {
            range = Some(value);
        }
    }
    match range.as_deref() {
        None | Some("90d") => Ok(Some(90)),
        Some("30d") => Ok(Some(30)),
        Some("all") => Ok(None),
        Some(_) => Err(field_error("range", "INVALID")),
    }
}

/// The grading tasks of `ai-media` whose model changes move the bands of a skill.
fn grading_tasks(skill: Skill) -> &'static [&'static str] {
    match skill {
        Skill::Writing => &["grade.writing"],
        Skill::Speaking => &["grade.speaking", "pronunciation.score"],
        Skill::Listening | Skill::Reading => &[],
    }
}

/// `GET /api/v1/progress/skills/{skill}`
pub async fn skill(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(skill): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let skill = Skill::parse(&skill).ok_or_else(ApiError::not_found)?;
    let now = state.clock.now();
    let since: Option<OffsetDateTime> = days_of_range(&uri)?.map(|days| now - Duration::days(days));
    let available = skill == Skill::Listening;
    let mut conn = state.pool.acquire().await?;
    let (rows, level): (Vec<Row>, Value) = if available {
        let rows =
            attempt_progress::of_skill(&mut conn, caller.user_id, skill.as_str(), "UTC").await?;
        let level = listening_level(&mut conn, caller.user_id).await?;
        (rows, level)
    } else {
        (Vec::new(), Value::Null)
    };
    let tasks = grading_tasks(skill);
    let models = if tasks.is_empty() {
        Vec::new()
    } else {
        let limit = i64::try_from(view::MAX_MARKERS).unwrap_or(i64::MAX);
        attempt_progress::model_changes(&mut conn, tasks, since, limit).await?
    };
    drop(conn);
    let points = band::points(&view::attempts_of(&rows), now);
    let tables: Vec<OffsetDateTime> = view::table_changes(&points)
        .into_iter()
        .filter(|at| since.is_none_or(|since| *at >= since))
        .collect();
    let (by_type, by_topic) = view::accuracy(
        rows.iter()
            .filter(|row| since.is_none_or(|since| row.submitted_at >= since)),
    );
    let body = json!({
        "skill": skill.as_str(),
        "available": available,
        "points": view::line(&points, since, false),
        "ai_points": view::line(&points, since, true),
        "markers": view::markers(&tables, &models),
        "by_question_type": by_type,
        "by_topic": by_topic,
        "level": level,
        // The audio of a Listening test sets the time, so its speed says nothing.
        "median_seconds_per_question": Value::Null,
        "compare": view::compare(&rows),
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// The Listening level and what leads on from it.
async fn listening_level(conn: &mut sqlx::PgConnection, user_id: Uuid) -> ApiResult<Value> {
    let current = listening::level_of(conn, user_id)
        .await
        .map_err(store_error)?
        .map_or(DEFAULT_LEVEL, |stored| stored.level);
    let missing: Vec<Value> = (current < MAX_LEVEL)
        .then(|| Reason::next_part("listening").to_json())
        .into_iter()
        .collect();
    Ok(json!({"current": current, "missing": missing}))
}

/// `GET /api/v1/progress/grammar`
pub async fn grammar_mastery(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let topics = grammar::topic_map(&mut conn, caller.user_id)
        .await
        .map_err(store_error)?;
    drop(conn);
    let levels: Vec<Value> = (1..=4_i16)
        .map(|level| {
            let count = |mastery: Option<Mastery>| {
                topics
                    .iter()
                    .filter(|topic| topic.level == level && topic.mastery == mastery)
                    .count()
            };
            json!({
                "level": level,
                "not_started": count(None),
                "learning": count(Some(Mastery::Learning)),
                "good_at_exercises": count(Some(Mastery::GoodAtExercises)),
                "usable": count(Some(Mastery::Usable)),
            })
        })
        .collect();
    let listed: Vec<Value> = topics
        .iter()
        .take(MAX_TOPICS)
        .map(|topic| {
            json!({
                "topic_code": topic.code,
                "title": title_json(topic),
                "mastery": topic.mastery.map_or(NOT_STARTED, Mastery::as_str),
                "next_review_at": topic.next_review_at.map(view::timestamp),
            })
        })
        .collect();
    let body = json!({"levels": levels, "topics": listed});
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
