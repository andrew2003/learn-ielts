//! Imports: start one, read its state, choose tests, confirm the audio map, run a step again.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{Call, Reply, require_key, run};
use super::paging::{DEFAULT_LIMIT, cut_page, parse_cursor, parse_limit};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::flow::ImportKind;
use crate::store::Ctx;
use crate::store::imports::{
    self, ImportEnv, ImportError, ImportView, MapEntry, NewImport, PageMove, ProblemView,
};

impl From<ImportError> for ApiError {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::NotFound => Self::not_found(),
            ImportError::NoUsableFile => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "NO_USABLE_FILE",
                "None of the files can be used.",
            ),
            ImportError::Duplicate { existing } => Self::new(
                StatusCode::CONFLICT,
                "DUPLICATE_IMPORT",
                "These files were imported before.",
            )
            .with_member("existing_import_id", json!(existing)),
            ImportError::NotAvailable => Self::with_errors(
                StatusCode::UNPROCESSABLE_ENTITY,
                "NOT_AVAILABLE",
                "This kind is not available yet.",
                vec![FieldError::new("kind", "NOT_AVAILABLE")],
            ),
            ImportError::Validation(errors) => Self::from(Problem::validation(errors)),
            ImportError::PartDuplicated(errors) => Self::with_errors(
                StatusCode::UNPROCESSABLE_ENTITY,
                "PART_DUPLICATED",
                "A part is given twice.",
                errors,
            ),
            ImportError::NotReady => Self::new(
                StatusCode::CONFLICT,
                "NOT_READY",
                "The step has not finished yet.",
            ),
            ImportError::StepNotFailed => Self::new(
                StatusCode::CONFLICT,
                "STEP_NOT_FAILED",
                "This step did not fail.",
            ),
            ImportError::NoProblem => Self::new(
                StatusCode::CONFLICT,
                "NO_PROBLEM",
                "This file has no problem to fix.",
            ),
            ImportError::RejectedAgain => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "REJECTED_AGAIN",
                "This file was already tried.",
            ),
            ImportError::NotADraft => Self::new(
                StatusCode::CONFLICT,
                "NOT_A_DRAFT",
                "This import is already completed.",
            ),
            ImportError::Database(error) => Self::from(error),
            ImportError::Event(error) => Self::from(error),
        }
    }
}

fn env(state: &AppState) -> ImportEnv<'_> {
    ImportEnv {
        ctx: Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        },
        outbox: &state.outbox,
    }
}

fn state_json(view: &ImportView) -> Value {
    let steps: Vec<Value> = view
        .steps
        .iter()
        .map(|step| {
            let mut item = json!({"name": step.step.as_str(), "status": step.status.as_str()});
            if let Value::Object(map) = &mut item {
                if step.warnings > 0 {
                    map.insert("warnings".to_owned(), json!(step.warnings));
                }
                if let Some(code) = &step.code {
                    map.insert("code".to_owned(), json!(code));
                }
                if let Some(retryable) = step.retryable {
                    map.insert("retryable".to_owned(), json!(retryable));
                }
                if let Some(skipped) = &step.skipped {
                    let list: Vec<Value> = skipped
                        .iter()
                        .map(|(file_id, code)| json!({"file_id": file_id, "code": code}))
                        .collect();
                    map.insert("skipped".to_owned(), json!(list));
                }
                if let Some(parts) = &step.parts {
                    let list: Vec<Value> = parts
                        .iter()
                        .map(|part| {
                            let mut entry = json!({
                                "part": part.part,
                                "status": if part.done { "done" } else { "failed" },
                            });
                            if let (Some(code), Value::Object(fields)) = (&part.code, &mut entry) {
                                fields.insert("code".to_owned(), json!(code));
                            }
                            entry
                        })
                        .collect();
                    map.insert("parts".to_owned(), json!(list));
                }
            }
            item
        })
        .collect();
    let mut sections = match view.listening {
        Some((questions, needs_check)) => {
            json!({"listening": {"questions": questions, "needs_check": needs_check}})
        }
        None => json!({}),
    };
    if let Some(map) = sections.as_object_mut() {
        for (skill, pages) in &view.originals {
            map.insert(
                skill.clone(),
                json!({"state": "stored_original", "pages": pages}),
            );
        }
    }
    let mut state = json!({
        "id": view.id,
        "kind": view.kind.as_str(),
        "state": view.state,
        "selected_tests": view.selected_tests,
        "steps": steps,
        "sections": sections,
    });
    if let (false, Some(map)) = (view.problems.is_empty(), state.as_object_mut()) {
        map.insert("problems".to_owned(), problems_json(&view.problems));
    }
    state
}

fn problems_json(problems: &[ProblemView]) -> Value {
    let list: Vec<Value> = problems
        .iter()
        .map(|problem| {
            let mut item = json!({
                "slot": problem.slot,
                "file_id": problem.file_id,
                "step": problem.step,
                "code": problem.code,
                "fix": problem.fix.as_str(),
                "status": if problem.rejected { "rejected" } else { "open" },
                "attempts": problem.attempts,
            });
            if let Some(map) = item.as_object_mut() {
                if let Some(part) = problem.part {
                    map.insert("part".to_owned(), json!(part));
                }
                if let Some(page) = problem.page {
                    map.insert("page".to_owned(), json!(page));
                }
            }
            item
        })
        .collect();
    Value::Array(list)
}

fn etag(view: &ImportView) -> String {
    format!("W/\"{}\"", view.revision)
}

fn parse_create(bytes: &[u8]) -> ApiResult<NewImport> {
    let map = parse_object(bytes, &["kind", "file_ids", "youtube_url", "youtube_part"])?;
    let mut reader = FieldReader::new();
    let kind = reader.string(&map, "kind");
    let list = reader.array(&map, "file_ids");
    let mut file_ids = Vec::new();
    for (index, item) in list.into_iter().flatten().enumerate() {
        match item.as_str().and_then(|text| Uuid::parse_str(text).ok()) {
            Some(id) => file_ids.push(id),
            None => reader.invalid(&format!("file_ids[{index}]")),
        }
    }
    if list.is_some_and(|items| items.is_empty() || items.len() > 50) {
        reader.invalid("file_ids");
    }
    let youtube_url = match map.get("youtube_url") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => {
            reader.invalid("youtube_url");
            None
        }
    };
    let youtube_part = match map.get("youtube_part") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(n) if (1..=4).contains(&n) => Some(n),
            _ => {
                reader.invalid("youtube_part");
                None
            }
        },
    };
    if youtube_part.is_some() && youtube_url.as_deref().is_none_or(|u| u.trim().is_empty()) {
        reader.invalid("youtube_part");
    }
    let kind = kind.and_then(ImportKind::parse);
    if kind.is_none() && map.get("kind").is_some_and(Value::is_string) {
        reader.invalid("kind");
    }
    reader.finish()?;
    kind.map(|kind| NewImport {
        kind,
        file_ids,
        youtube_url,
        youtube_part,
    })
    .ok_or_else(|| ApiError::from(Problem::bad_request("The body is not valid.")))
}

/// The `202` answer, read inside the write's transaction so a stored replay never depends on a
/// read after the commit.
async fn accepted(conn: &mut PgConnection, owner: Uuid, id: Uuid) -> ApiResult<Reply> {
    let view = imports::get_import(conn, owner, id).await?;
    Ok(Reply::json(StatusCode::ACCEPTED, state_json(&view)))
}

pub async fn create_import(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let new = parse_create(&bytes)?;
        let mut tx = state.pool.begin().await?;
        let id = imports::create_import(&mut tx, env(&state), owner, &new).await?;
        let reply = accepted(&mut tx, owner, id).await?;
        tx.commit().await?;
        Ok(reply)
    })
    .await
}

pub async fn get_import(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let mut conn = state.pool.acquire().await?;
    let view = imports::get_import(&mut conn, caller.user_id, id).await?;
    Ok(Reply::json(StatusCode::OK, state_json(&view))
        .with_header(header::ETAG, &etag(&view))
        .into_response())
}

/// `deleteImport`: the draft goes to the trash.
pub async fn trash_import(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let id = parse_id(&import_id)?;
    imports::delete_import(&state.pool, caller.user_id, id, state.clock.now()).await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT).into_response())
}

pub async fn list_detected_tests(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let tests = imports::detected_tests(&state.pool, caller.user_id, id).await?;
    let items: Vec<Value> = tests
        .iter()
        .map(|test| {
            json!({
                "n": test.n,
                "printed_page": test.printed_page,
                "skills": test.skills,
                "audio_matched": test.audio_matched,
            })
        })
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}

fn parse_tests(bytes: &[u8]) -> ApiResult<Vec<i32>> {
    let map = parse_object(bytes, &["tests"])?;
    let mut reader = FieldReader::new();
    let list = reader.array(&map, "tests");
    let mut tests = Vec::new();
    for (index, item) in list.into_iter().flatten().enumerate() {
        match item
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n >= 1)
        {
            Some(n) => tests.push(n),
            None => reader.invalid(&format!("tests[{index}]")),
        }
    }
    if list.is_some_and(|items| items.is_empty() || items.len() > 4) {
        reader.invalid("tests");
    }
    reader.finish()?;
    Ok(tests)
}

pub async fn select_tests(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let bytes = read_body(body).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let tests = parse_tests(&bytes)?;
        let mut tx = state.pool.begin().await?;
        imports::select_tests(&mut tx, env(&state), owner, id, &tests).await?;
        let reply = accepted(&mut tx, owner, id).await?;
        tx.commit().await?;
        Ok(reply)
    })
    .await
}

fn parse_map(bytes: &[u8]) -> ApiResult<Vec<MapEntry>> {
    let map = parse_object(bytes, &["items"])?;
    let mut reader = FieldReader::new();
    let list = reader.array(&map, "items");
    let mut items = Vec::new();
    for (index, item) in list.into_iter().flatten().enumerate() {
        let file_id = item
            .get("file_id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse_str(text).ok());
        let test = item
            .get("test")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n >= 1);
        let part = item
            .get("part")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| (1..=4).contains(n));
        match (file_id, test, part) {
            (Some(file_id), Some(test), Some(part)) => items.push(MapEntry {
                file_id,
                test,
                part,
            }),
            _ => reader.invalid(&format!("items[{index}]")),
        }
    }
    if list.is_some_and(|items| items.len() > 50) {
        reader.invalid("items");
    }
    reader.finish()?;
    Ok(items)
}

/// `getAudioMap`: the confirmed map, or the suggestions drawn from the file names.
pub async fn get_audio_map(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let view = imports::audio_map_view(&state.pool, caller.user_id, id).await?;
    let items: Vec<Value> = view
        .items
        .iter()
        .map(|item| {
            let mut entry = json!({
                "file_id": item.file_id,
                "filename": item.filename,
                "test": item.test,
                "part": item.part,
                "origin": item.origin.as_str(),
            });
            if let (Some(duration), Some(map)) = (item.duration_ms, entry.as_object_mut()) {
                map.insert("duration_ms".to_owned(), json!(duration));
            }
            entry
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"confirmed": view.confirmed, "items": items}),
    )
    .into_response())
}

pub async fn set_audio_map(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let id = parse_id(&import_id)?;
    let bytes = read_body(body).await?;
    let items = parse_map(&bytes)?;
    let mut tx = state.pool.begin().await?;
    let saved = imports::set_audio_map(&mut tx, env(&state), caller.user_id, id, &items).await?;
    tx.commit().await?;
    let confirmed: Vec<Value> = saved
        .iter()
        .map(|item| json!({"file_id": item.file_id, "test": item.test, "part": item.part}))
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": confirmed})).into_response())
}

fn parse_retry(bytes: &[u8]) -> ApiResult<(String, Option<String>)> {
    let map = parse_object(bytes, &["step", "skill"])?;
    let mut reader = FieldReader::new();
    let step = reader.string(&map, "step").map(str::to_owned);
    let skill = match map.get("skill") {
        None | Some(Value::Null) => None,
        Some(Value::String(text))
            if matches!(
                text.as_str(),
                "listening" | "reading" | "writing" | "speaking"
            ) =>
        {
            Some(text.clone())
        }
        Some(_) => {
            reader.invalid("skill");
            None
        }
    };
    reader.finish()?;
    step.map(|step| (step, skill))
        .ok_or_else(|| ApiError::from(Problem::bad_request("The body is not valid.")))
}

pub async fn retry_import(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let bytes = read_body(body).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let (step, skill) = parse_retry(&bytes)?;
        let mut tx = state.pool.begin().await?;
        imports::retry(&mut tx, env(&state), owner, id, &step, skill.as_deref()).await?;
        let reply = accepted(&mut tx, owner, id).await?;
        tx.commit().await?;
        Ok(reply)
    })
    .await
}

fn parse_replace(bytes: &[u8]) -> ApiResult<Uuid> {
    let map = parse_object(bytes, &["file_id"])?;
    let mut reader = FieldReader::new();
    let file_id = reader
        .string(&map, "file_id")
        .and_then(|text| Uuid::parse_str(text).ok());
    if file_id.is_none() && map.get("file_id").is_some_and(Value::is_string) {
        reader.invalid("file_id");
    }
    reader.finish()?;
    file_id.ok_or_else(|| ApiError::from(Problem::bad_request("The body is not valid.")))
}

/// `putImportFile`: another file in the slot of a bad one.
pub async fn put_import_file(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path((import_id, slot)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let slot: i32 = slot
        .parse()
        .ok()
        .filter(|slot| *slot >= 1)
        .ok_or_else(ApiError::not_found)?;
    let bytes = read_body(body).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "PUT",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let file_id = parse_replace(&bytes)?;
        let mut tx = state.pool.begin().await?;
        imports::replace_file(&mut tx, env(&state), owner, id, slot, file_id).await?;
        let view = imports::get_import(&mut tx, owner, id).await?;
        let reply = Reply::json(StatusCode::OK, state_json(&view));
        tx.commit().await?;
        Ok(reply)
    })
    .await
}

fn parse_moves(bytes: &[u8]) -> ApiResult<Vec<PageMove>> {
    let map = parse_object(bytes, &["moves"])?;
    let mut reader = FieldReader::new();
    let list = reader.array(&map, "moves");
    let mut moves = Vec::new();
    for (index, item) in list.into_iter().flatten().enumerate() {
        let Some(object) = item.as_object() else {
            reader.invalid(&format!("moves[{index}]"));
            continue;
        };
        if object.keys().any(|key| key != "page" && key != "skill") {
            reader.invalid(&format!("moves[{index}]"));
            continue;
        }
        let page = object
            .get("page")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n >= 1);
        let skill = match object.get("skill").and_then(Value::as_str) {
            Some("reading") => Some(Some("reading")),
            Some("writing") => Some(Some("writing")),
            Some("speaking") => Some(Some("speaking")),
            Some("none") => Some(None),
            _ => None,
        };
        if page.is_none() {
            reader.invalid(&format!("moves[{index}].page"));
        }
        if skill.is_none() {
            reader.invalid(&format!("moves[{index}].skill"));
        }
        if let (Some(page), Some(skill)) = (page, skill) {
            moves.push(PageMove { page, skill });
        }
    }
    if list.is_some_and(|items| items.is_empty() || items.len() > 100) {
        reader.invalid("moves");
    }
    reader.finish()?;
    Ok(moves)
}

/// `moveImportOriginals`: a page kept as an original goes to another skill, or out.
pub async fn move_originals(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let bytes = read_body(body).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "PATCH",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let moves = parse_moves(&bytes)?;
        let mut tx = state.pool.begin().await?;
        imports::move_originals(&mut tx, env(&state), owner, id, &moves).await?;
        let view = imports::get_import(&mut tx, owner, id).await?;
        let reply = Reply::json(StatusCode::OK, state_json(&view));
        tx.commit().await?;
        Ok(reply)
    })
    .await
}

pub async fn list_imports(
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
        imports::list_imports(&state.pool, caller.user_id, state.clock.now(), limit, after).await?;
    let (rows, next_cursor, has_more) = cut_page(rows, limit, |row| (row.created_at, row.id));
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "kind": row.kind,
                "state": row.state,
                "created_at": rfc3339(row.created_at),
                "updated_at": rfc3339(row.updated_at),
                "stale": row.stale,
            })
        })
        .collect();
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}),
    )
    .into_response())
}
