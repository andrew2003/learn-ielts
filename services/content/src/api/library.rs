//! The library: finished tests and books of the caller.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use uuid::Uuid;

use super::body::{parse_id, query_pairs};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::Reply;
use super::paging::{DEFAULT_LIMIT, cut_page, parse_cursor, parse_limit};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::library::{SectionFacts, exam_allowed, is_complete, labels, reasons};
use crate::domain::tree::Skill;
use crate::store::library::{self, LibraryError, TestFilter, TestRow, TestSetRow};

const MAX_SEARCH_CHARS: usize = 100;

impl From<LibraryError> for ApiError {
    fn from(error: LibraryError) -> Self {
        match error {
            LibraryError::NotFound => Self::not_found(),
            LibraryError::Withdrawn => problems::withdrawn(),
            LibraryError::Database(error) => Self::from(error),
        }
    }
}

fn skills_of(facts: &[SectionFacts]) -> Vec<&'static str> {
    facts.iter().map(|section| section.skill.as_str()).collect()
}

fn summary(row: &TestRow, facts: &[SectionFacts]) -> Value {
    json!({
        "id": row.id,
        "title": row.title,
        "source": row.source,
        "trust": row.trust,
        "skills": skills_of(facts),
        "labels": labels(&row.visibility, facts),
    })
}

fn set_summary(row: &TestSetRow) -> Value {
    json!({
        "id": row.id,
        "title": row.title,
        "test_count": row.test_count,
        "source": row.source,
        "created_at": rfc3339(row.created_at),
    })
}

fn ok(body: Value) -> ApiResult<Response> {
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

fn non_empty(value: String) -> Option<String> {
    Some(value).filter(|text| !text.is_empty())
}

pub async fn list_test_sets(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let mut limit = DEFAULT_LIMIT;
    let mut after = None;
    for (name, value) in query_pairs(&uri) {
        match name.as_str() {
            "limit" => limit = parse_limit(&value)?,
            "cursor" => after = Some(parse_cursor(&value)?),
            _ => {}
        }
    }
    let rows = library::list_test_sets(&state.pool, caller.user_id, limit, after).await?;
    let (rows, next_cursor, has_more) = cut_page(rows, limit, |row| (row.created_at, row.id));
    let items: Vec<Value> = rows.iter().map(set_summary).collect();
    ok(json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}))
}

pub async fn get_test_set(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(test_set_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&test_set_id)?;
    let (set, tests) = library::get_test_set(&state.pool, caller.user_id, id).await?;
    let ids: Vec<Uuid> = tests.iter().map(|test| test.id).collect();
    let facts = library::section_facts(&state.pool, caller.user_id, &ids).await?;
    let items: Vec<Value> = tests
        .iter()
        .map(|test| summary(test, facts.get(&test.id).map_or(&[][..], Vec::as_slice)))
        .collect();
    let mut body = set_summary(&set);
    if let Value::Object(map) = &mut body {
        map.insert("tests".to_owned(), Value::Array(items));
    }
    ok(body)
}

fn parse_filter(uri: &Uri) -> ApiResult<(TestFilter, i64, super::paging::After)> {
    let mut filter = TestFilter::default();
    let mut limit = DEFAULT_LIMIT;
    let mut after = None;
    let mut errors = Vec::new();
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "limit" => limit = parse_limit(&value)?,
            "cursor" => after = Some(parse_cursor(&value)?),
            "skill" => match Skill::parse(&value) {
                Some(skill) => filter.skill = Some(skill),
                None => errors.push(FieldError::new("skill", "INVALID")),
            },
            "question_type" => filter.question_type = non_empty(value),
            "topic" => filter.topic = non_empty(value),
            "source" => filter.source = non_empty(value),
            "trust" => filter.trust = non_empty(value),
            "q" => {
                if value.chars().count() > MAX_SEARCH_CHARS {
                    errors.push(FieldError::new("q", "TOO_LONG"));
                } else {
                    filter.title_contains = non_empty(value);
                }
            }
            _ => {}
        }
    }
    if errors.is_empty() {
        Ok((filter, limit, after))
    } else {
        Err(ApiError::from(Problem::validation(errors)))
    }
}

pub async fn list_tests(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let (filter, limit, after) = parse_filter(&uri)?;
    let rows = library::list_tests(&state.pool, caller.user_id, &filter, limit, after).await?;
    let (rows, next_cursor, has_more) = cut_page(rows, limit, |row| (row.created_at, row.id));
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let facts: BTreeMap<Uuid, Vec<SectionFacts>> =
        library::section_facts(&state.pool, caller.user_id, &ids).await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|row| summary(row, facts.get(&row.id).map_or(&[][..], Vec::as_slice)))
        .collect();
    ok(json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}))
}

pub async fn get_test(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(test_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&test_id)?;
    let row = library::get_test(&state.pool, caller.user_id, id).await?;
    let facts = library::section_facts(&state.pool, caller.user_id, &[id]).await?;
    let sections = facts.get(&id).map_or(&[][..], Vec::as_slice);
    let items: Vec<Value> = sections
        .iter()
        .map(|section| {
            json!({
                "id": section.section_id,
                "skill": section.skill.as_str(),
                "complete": is_complete(section),
                "exam_allowed": exam_allowed(section),
                "reasons": reasons(section).into_iter().map(|reason| reason.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();
    ok(json!({
        "id": row.id,
        "title": row.title,
        "source": row.source,
        "trust": row.trust,
        "labels": labels(&row.visibility, sections),
        "visibility": row.visibility,
        "sections": items,
    }))
}
