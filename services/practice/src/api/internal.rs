//! Calls for other services. The detail of a graded attempt holds the learner's answers and the
//! keys: it never goes into a log.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::problem::Problem;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::body::{field_error, parse_id};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use super::views::timestamp;
use crate::app::AppState;
use crate::domain::clock;
use crate::domain::snapshot::Snapshot;
use crate::store::{attempts, grades, snapshots};

#[derive(Deserialize)]
struct Evidence {
    text: String,
    #[serde(default)]
    start_ms: Option<i32>,
    #[serde(default)]
    end_ms: Option<i32>,
}

#[derive(Deserialize)]
struct Group {
    id: Uuid,
    questions: Vec<u32>,
    order: String,
}

#[derive(Deserialize)]
struct Item {
    question_id: Uuid,
    number: u32,
    part: u32,
    #[serde(default)]
    given: Value,
    correct: bool,
    accepted: Vec<String>,
    #[serde(default)]
    evidence: Option<Evidence>,
    #[serde(default)]
    group: Option<Group>,
}

impl Item {
    fn to_json(&self, kind: Option<&str>, topic: Option<&str>) -> Value {
        let mut item = Map::new();
        item.insert("question_id".to_owned(), json!(self.question_id));
        item.insert("number".to_owned(), json!(self.number));
        item.insert("part".to_owned(), json!(self.part));
        if let Some(kind) = kind {
            item.insert("type".to_owned(), json!(kind));
        }
        if let Some(topic) = topic {
            item.insert("topic".to_owned(), json!(topic));
        }
        item.insert("correct".to_owned(), json!(self.correct));
        item.insert("given".to_owned(), self.given.clone());
        item.insert("accepted".to_owned(), json!(self.accepted));
        if let Some(evidence) = &self.evidence {
            let mut value = Map::new();
            value.insert("text".to_owned(), json!(evidence.text));
            if let (Some(start), Some(end)) = (evidence.start_ms, evidence.end_ms) {
                value.insert("start_ms".to_owned(), json!(start));
                value.insert("end_ms".to_owned(), json!(end));
            }
            item.insert("evidence".to_owned(), Value::Object(value));
        }
        if let Some(group) = &self.group {
            item.insert(
                "group".to_owned(),
                json!({"id": group.id, "questions": group.questions, "order": group.order}),
            );
        }
        Value::Object(item)
    }
}

struct DetailQuery {
    user_id: Uuid,
    grade_version: Option<i32>,
}

/// `user_id` once and a UUID; `grade_version`, when given, once and at least 1.
fn detail_query(uri: &Uri) -> ApiResult<DetailQuery> {
    let pairs: Vec<(&str, &str)> = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .collect();
    let single = |name: &str| -> ApiResult<Option<&str>> {
        let mut found = pairs.iter().filter(|(key, _)| *key == name);
        match (found.next(), found.next()) {
            (None, _) => Ok(None),
            (Some((_, value)), None) => Ok(Some(*value)),
            (Some(_), Some(_)) => Err(field_error(name, "INVALID")),
        }
    };
    let user_id = match single("user_id")? {
        None => return Err(field_error("user_id", "REQUIRED")),
        Some(text) => Uuid::parse_str(text).map_err(|_| field_error("user_id", "INVALID"))?,
    };
    let grade_version = match single("grade_version")? {
        None => None,
        Some(text) => match text.parse::<i32>() {
            Ok(version) if version >= 1 => Some(version),
            _ => return Err(field_error("grade_version", "INVALID")),
        },
    };
    Ok(DetailQuery {
        user_id,
        grade_version,
    })
}

fn not_graded() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "NOT_GRADED", "Not graded")
        .with_detail("The attempt has no such grade.")
}

/// The type slug of each question, from the group it belongs to. Empty without groups.
fn group_types(snapshot: Option<&Snapshot>) -> BTreeMap<Uuid, String> {
    let Some(snapshot) = snapshot else {
        return BTreeMap::new();
    };
    let Some(groups) = &snapshot.question_groups else {
        return BTreeMap::new();
    };
    let by_position: BTreeMap<u32, &str> = groups
        .iter()
        .map(|group| (group.position, group.kind.as_str()))
        .collect();
    snapshot
        .questions
        .iter()
        .filter_map(|question| {
            let kind = by_position.get(&question.question_group?)?;
            Some((question.id, (*kind).to_owned()))
        })
        .collect()
}

fn part_topic(snapshot: Option<&Snapshot>, part: u32) -> Option<&str> {
    snapshot?
        .parts
        .iter()
        .find(|info| u32::from(info.part) == part)?
        .topic
        .as_deref()
}

/// What the statistics need besides the questions. A field with no value is left out: an attempt
/// saved before the section carried these facts has none.
fn optional_fields(
    submitted_at: Option<OffsetDateTime>,
    grade: &grades::GradeRow,
    snapshot: Option<&Snapshot>,
) -> [(&'static str, Option<Value>); 7] {
    [
        ("submitted_at", submitted_at.map(|at| json!(timestamp(at)))),
        ("max", Some(json!(grade.max))),
        ("band", grade.band.map(|band| json!(band))),
        (
            "band_note",
            grade.band_note.as_ref().map(|note| json!(note)),
        ),
        (
            "band_table_version",
            grade.band_table_version.map(|version| json!(version)),
        ),
        (
            "source_kind",
            snapshot
                .and_then(|snapshot| snapshot.source_kind.as_ref())
                .map(|kind| json!(kind)),
        ),
        (
            "trust",
            snapshot
                .and_then(|snapshot| snapshot.trust.as_ref())
                .map(|trust| json!(trust)),
        ),
    ]
}

/// `GET /internal/v1/attempts/{attempt_id}/detail`
pub async fn get_attempt_detail(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    Path(attempt_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let id = parse_id(&attempt_id)?;
    let query = detail_query(&uri)?;
    let mut conn = state.pool.acquire().await?;
    let row = attempts::get_owned(&mut conn, query.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let grade = grades::version(&mut conn, id, query.grade_version)
        .await?
        .ok_or_else(not_graded)?;
    let snapshot = snapshots::get(&mut conn, id).await?;
    drop(conn);
    let types = group_types(snapshot.as_ref());
    let Value::Array(stored) = &grade.items.0 else {
        tracing::error!("a stored grade has no list of items");
        return Err(ApiError::from(Problem::internal()));
    };
    let mut items = Vec::with_capacity(stored.len());
    for value in stored {
        match Item::deserialize(value) {
            Ok(item) => items.push(item),
            Err(_) => {
                tracing::error!("a stored grade item has an unknown shape");
                return Err(ApiError::from(Problem::internal()));
            }
        }
    }
    items.sort_by_key(|item| item.number);
    let questions: Vec<Value> = items
        .iter()
        .map(|item| {
            item.to_json(
                types.get(&item.question_id).map(String::as_str),
                part_topic(snapshot.as_ref(), item.part),
            )
        })
        .collect();
    let mut body = json!({
        "attempt_id": row.id,
        "user_id": row.user_id,
        "skill": row.skill,
        "mode": row.mode,
        "state": row.state,
        "section_id": row.section_id,
        "test_id": row.test_id,
        "version_id": row.version_id,
        "grade_version": grade.grade_version,
        "graded_at": timestamp(grade.created_at),
        "flags": grade.flags,
        "questions": questions,
    });
    if let Some(map) = body.as_object_mut() {
        for (name, value) in optional_fields(row.submitted_at, &grade, snapshot.as_ref()) {
            if let Some(value) = value {
                map.insert(name.to_owned(), value);
            }
        }
    }
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `GET /internal/v1/attempts/{attempt_id}`: whose practice this is and on which section, graded
/// or not. Only `learning` asks.
pub async fn get_attempt_summary(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    Path(attempt_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    if caller.service != "learning" {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "This service may not do this.",
        ));
    }
    let id = parse_id(&attempt_id)?;
    let query = detail_query(&uri)?;
    let mut conn = state.pool.acquire().await?;
    let row = attempts::get_owned(&mut conn, query.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let body = json!({
        "attempt_id": row.id,
        "mode": row.mode,
        "skill": row.skill,
        "state": row.state,
        "section_id": row.section_id,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `GET /internal/v1/users/{user_id}/active-exam`
pub async fn get_active_exam(
    State(state): State<Arc<AppState>>,
    _caller: ServiceCaller,
    Path(user_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = parse_id(&user_id)?;
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let found = attempts::unfinished_exam(&mut conn, user_id).await?;
    drop(conn);
    let open = found.filter(|exam| {
        clock::exam_is_open(&exam.state, exam.deadline_at, exam.lease_last_seen_at, now)
    });
    let body = match open {
        Some(exam) => json!({
            "attempt_id": exam.id,
            "section_ids": [exam.section_id],
            "server_time": timestamp(now),
        }),
        None => json!({
            "attempt_id": null,
            "section_ids": [],
            "server_time": timestamp(now),
        }),
    };
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
