//! The library: finished tests and books of the caller.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use common::taxonomy::{QuestionType, Skill as ListSkill, Topic};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

use super::body::{parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Call, Reply, run};
use super::paging::{DEFAULT_LIMIT, cut_page, parse_cursor, parse_limit};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::labels::{self, Classification, Label, LabelSource, label_json};
use crate::domain::library::{
    SectionFacts, TRASH_DAYS, exam_allowed, is_complete, labels_with, reasons,
};
use crate::domain::tree::Skill;
use crate::store::Ctx;
use crate::store::labels::{self as label_store, TestLabels, UpdateError};
use crate::store::library::{self, LibraryError, TestFilter, TestRow, TestSetRow};
use crate::store::trash::{self, TrashError};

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

fn summary(
    row: &TestRow,
    facts: &[SectionFacts],
    labelled: Option<&TestLabels>,
    classification: Classification,
) -> Value {
    json!({
        "id": row.id,
        "title": row.title,
        "source": row.source,
        "trust": row.trust,
        "skills": skills_of(facts),
        "labels": labels_with(&row.visibility, facts, &row.source, classification),
        "topic": label_json(labelled.and_then(TestLabels::topic).as_ref()),
        "classification": classification.as_str(),
    })
}

/// The summaries of a page of tests: three statements whatever the number of tests.
async fn summaries(state: &AppState, caller: Uuid, rows: &[TestRow]) -> ApiResult<Vec<Value>> {
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let facts = library::section_facts(&state.pool, caller, &ids).await?;
    let page = label_store::load(&state.pool, caller, &ids).await?;
    Ok(rows
        .iter()
        .map(|row| {
            summary(
                row,
                facts.get(&row.id).map_or(&[][..], Vec::as_slice),
                page.labels.get(&row.id),
                page.classification_of(row.id),
            )
        })
        .collect())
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
    let items = summaries(&state, caller.user_id, &tests).await?;
    let mut body = set_summary(&set);
    if let Value::Object(map) = &mut body {
        map.insert("tests".to_owned(), Value::Array(items));
    }
    ok(body)
}

fn is_question_type(slug: &str) -> bool {
    [
        ListSkill::Listening,
        ListSkill::Reading,
        ListSkill::Writing,
        ListSkill::Speaking,
    ]
    .into_iter()
    .any(|skill| QuestionType::parse(skill, slug).is_some())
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
            "question_type" => match non_empty(value) {
                None => {}
                Some(slug) if is_question_type(&slug) => filter.question_type = Some(slug),
                Some(_) => errors.push(FieldError::new("question_type", "INVALID")),
            },
            "topic" => match non_empty(value) {
                None => {}
                Some(code) if Topic::parse(&code).is_some() => filter.topic = Some(code),
                Some(_) => errors.push(FieldError::new("topic", "INVALID")),
            },
            "done" => match value.as_str() {
                "true" => filter.done = Some(true),
                "false" => filter.done = Some(false),
                _ => errors.push(FieldError::new("done", "INVALID")),
            },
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
    let items = summaries(&state, caller.user_id, &rows).await?;
    ok(json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}))
}

/// The body of `getTest`: sections with the labels of their parts and groups.
async fn test_detail(state: &AppState, caller: Uuid, id: Uuid) -> ApiResult<Value> {
    let row = library::get_test(&state.pool, caller, id).await?;
    let facts = library::section_facts(&state.pool, caller, &[id]).await?;
    let sections = facts.get(&id).map_or(&[][..], Vec::as_slice);
    let page = label_store::load(&state.pool, caller, &[id]).await?;
    let labelled = page.labels.get(&id);
    let classification = page.classification_of(id);
    let groups = label_store::groups_of(&state.pool, caller, id).await?;
    let originals = library::stored_originals(&state.pool, caller, id).await?;
    let items: Vec<Value> = sections
        .iter()
        .map(|section| {
            let own: Vec<&label_store::GroupRow> = groups
                .iter()
                .filter(|group| group.section_id == section.section_id)
                .collect();
            let listening = section.skill == Skill::Listening;
            let mut parts: Vec<i32> = own.iter().map(|group| group.part).collect();
            parts.sort_unstable();
            parts.dedup();
            json!({
                "id": section.section_id,
                "skill": section.skill.as_str(),
                "complete": is_complete(section),
                "exam_allowed": exam_allowed(section),
                "reasons": reasons(section).into_iter().map(|reason| reason.as_str()).collect::<Vec<_>>(),
                "parts": parts.iter().map(|part| {
                    let short = i16::try_from(*part).unwrap_or(0);
                    let context = labelled.filter(|_| listening).and_then(|l| l.context(short));
                    let accent = labelled.filter(|_| listening).and_then(|l| l.accent(short));
                    json!({
                        "part": part,
                        "context": label_json(context.as_ref()),
                        "accent": label_json(accent.as_ref()),
                    })
                }).collect::<Vec<_>>(),
                "groups": own.iter().map(|group| {
                    let label = group_label(group, section.skill, listening, labelled);
                    json!({
                        "position": group.position,
                        "part": group.part,
                        "first_question": group.first_question,
                        "last_question": group.last_question,
                        "question_type": label_json(label.as_ref()),
                    })
                }).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "id": row.id,
        "title": row.title,
        "source": row.source,
        "trust": row.trust,
        "labels": labels_with(&row.visibility, sections, &row.source, classification),
        "visibility": row.visibility,
        "topic": label_json(labelled.and_then(TestLabels::topic).as_ref()),
        "classification": classification.as_str(),
        "stored_originals": originals
            .iter()
            .map(|(skill, pages)| json!({"skill": skill, "pages": pages}))
            .collect::<Vec<_>>(),
        "sections": items,
    }))
}

/// The label of a group: the person's, else the AI's, else the type the import recognised when it
/// is on the fixed list.
fn group_label(
    group: &label_store::GroupRow,
    skill: Skill,
    listening: bool,
    labelled: Option<&TestLabels>,
) -> Option<Label> {
    labelled
        .filter(|_| listening)
        .and_then(|l| l.question_type(group.first_question))
        .or_else(|| {
            let list_skill = ListSkill::parse(skill.as_str())?;
            let slug = group.recognised.as_deref()?;
            QuestionType::parse(list_skill, slug).map(|found| Label {
                value: found.as_str().to_owned(),
                source: LabelSource::Import,
            })
        })
}

pub async fn get_test(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(test_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&test_id)?;
    ok(test_detail(&state, caller.user_id, id).await?)
}

impl From<UpdateError> for ApiError {
    fn from(error: UpdateError) -> Self {
        match error {
            UpdateError::NotFound => Self::not_found(),
            UpdateError::Withdrawn => problems::withdrawn(),
            UpdateError::CopyrightBlocked => problems::copyright_blocked(),
            UpdateError::UnknownTarget(errors) => Self::from(Problem::validation(errors)),
            UpdateError::Database(error) => Self::from(error),
        }
    }
}

impl From<TrashError> for ApiError {
    fn from(error: TrashError) -> Self {
        match error {
            TrashError::NotFound => Self::not_found(),
            TrashError::NumberTaken => Self::new(
                StatusCode::CONFLICT,
                "NUMBER_TAKEN",
                "The number of this test in its book was taken.",
            ),
            TrashError::Database(error) => Self::from(error),
        }
    }
}

/// `PATCH /api/v1/tests/{test_id}`
pub async fn update_test(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(test_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let user = caller.user_id;
    let call = Call {
        scope: user,
        method: "PATCH",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let id = parse_id(&test_id)?;
        library::get_test(&state.pool, user, id).await?;
        let map = parse_object(&bytes, &["title", "labels", "visibility"])?;
        let update = labels::parse_update(&map)
            .map_err(|errors| ApiError::from(Problem::validation(errors)))?;
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let mut tx = state.pool.begin().await?;
        label_store::update_test(&mut tx, ctx, user, id, &update).await?;
        tx.commit().await?;
        Ok(Reply::json(
            StatusCode::OK,
            test_detail(&state, user, id).await?,
        ))
    })
    .await
}

/// `DELETE /api/v1/tests/{test_id}`
pub async fn delete_test(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(test_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = caller.user_id;
    let call = Call {
        scope: user,
        method: "DELETE",
        path: uri.path(),
        headers: &headers,
        body: &[],
    };
    run(&state, call, || async {
        let id = parse_id(&test_id)?;
        trash::delete_test(&state.pool, user, id, state.clock.now()).await?;
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    })
    .await
}

/// `GET /api/v1/trash/tests`
pub async fn list_trashed_tests(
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
    let rows =
        trash::list_trashed(&state.pool, caller.user_id, state.clock.now(), limit, after).await?;
    let (rows, next_cursor, has_more) = cut_page(rows, limit, |row| (row.deleted_at, row.id));
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "title": row.title,
                "source": row.source_kind,
                "skills": row.skills,
                "deleted_at": rfc3339(row.deleted_at),
                "purge_at": rfc3339(row.deleted_at + Duration::days(TRASH_DAYS)),
            })
        })
        .collect();
    ok(json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}))
}

/// `POST /api/v1/trash/tests/{test_id}/restore`
pub async fn restore_test(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(test_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = caller.user_id;
    let call = Call {
        scope: user,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &[],
    };
    run(&state, call, || async {
        let id = parse_id(&test_id)?;
        trash::restore_test(&state.pool, user, id, state.clock.now()).await?;
        let row = library::get_restored_test(&state.pool, user, id).await?;
        let mut items = summaries(&state, user, &[row]).await?;
        Ok(Reply::json(
            StatusCode::OK,
            items.pop().unwrap_or(Value::Null),
        ))
    })
    .await
}
