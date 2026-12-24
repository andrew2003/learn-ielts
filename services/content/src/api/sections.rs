//! The draft section of an import: preview, edit with a list of operations, undo.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::body::{parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Call, Reply, run};
use crate::app::AppState;
use crate::domain::hints::NO_READING_TIME;
use crate::domain::ops::{MAX_OPS_PER_REQUEST, Op, OpKind};
use crate::domain::preview::{self, Ids};
use crate::domain::tree::{Skill, variants_error};
use crate::store::Ctx;
use crate::store::sections::{self, EditRequest, SectionError};
use crate::store::suggest;
use crate::store::tree::{SectionTree, load_section_version};

const MAX_FLAG_CHARS: usize = 100;

impl From<SectionError> for ApiError {
    fn from(error: SectionError) -> Self {
        match error {
            SectionError::NotFound => Self::not_found(),
            SectionError::NotReady => problems::not_ready(),
            SectionError::PreconditionFailed => problems::precondition_failed(),
            SectionError::NothingToUndo => problems::nothing_to_undo(),
            SectionError::Invalid(errors) => problems::operations(errors),
            SectionError::Database(error) => Self::from(error),
        }
    }
}

fn parse_skill(text: &str) -> ApiResult<Skill> {
    Skill::parse(text).ok_or_else(ApiError::not_found)
}

/// `W/"7"`, `"7"` and `7` all mean revision 7.
pub(super) fn parse_revision(value: &str) -> Option<i32> {
    let value = value.trim();
    let value = value.strip_prefix("W/").unwrap_or(value);
    value.trim_matches('"').parse().ok()
}

pub(super) fn etag(revision: i32) -> String {
    format!("W/\"{revision}\"")
}

/// The section as the owner sees it now, read after the write is committed.
async fn preview_reply(state: &AppState, owner: Uuid, version_id: Uuid) -> ApiResult<Reply> {
    let tree = load_section_version(&state.pool, owner, version_id)
        .await?
        .filter(|tree| tree.head.state == crate::store::tree::VersionState::Draft)
        .ok_or_else(ApiError::not_found)?;
    let body = preview_body(state, &tree).await?;
    Ok(Reply::json(StatusCode::OK, body).with_header(header::ETAG, &etag(tree.head.revision)))
}

/// The preview of a version that the caller has already checked access to.
pub(super) async fn preview_body(state: &AppState, tree: &SectionTree) -> ApiResult<Value> {
    let version_id = tree.head.version_id;
    let ids = Ids {
        groups: &tree.group_ids,
        answer_groups: &tree.answer_group_ids,
    };
    let dismissed = sections::dismissed_hint_parts(&state.pool, version_id).await?;
    let mut view = preview::build(
        tree.head.skill,
        tree.head.revision,
        &tree.content,
        ids,
        &dismissed,
    );
    let mut conn = state.pool.acquire().await?;
    view.warnings
        .extend(suggest::import_hints(&mut conn, version_id).await?);
    drop(conn);
    serde_json::to_value(&view).map_err(|error| {
        tracing::error!(error = %error, "cannot write the preview");
        ApiError::from(Problem::internal())
    })
}

pub async fn get_section(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path((import_id, skill)): Path<(String, String)>,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let skill = parse_skill(&skill)?;
    let mut conn = state.pool.acquire().await?;
    let draft = sections::find_draft(&mut conn, caller.user_id, id, skill, false).await?;
    drop(conn);
    Ok(preview_reply(&state, caller.user_id, draft.version_id)
        .await?
        .into_response())
}

fn op_errors(
    index: usize,
    map: &Map<String, Value>,
    allowed: &[&str],
    errors: &mut Vec<FieldError>,
) {
    for key in map.keys().filter(|key| !allowed.contains(&key.as_str())) {
        errors.push(FieldError::new(
            &format!("ops[{index}].{key}"),
            "UNKNOWN_FIELD",
        ));
    }
}

fn int_field(
    index: usize,
    map: &Map<String, Value>,
    name: &str,
    min: i64,
    max: i64,
    errors: &mut Vec<FieldError>,
) -> Option<i32> {
    let field = format!("ops[{index}].{name}");
    match map.get(name) {
        None => {
            errors.push(FieldError::new(&field, "REQUIRED"));
            None
        }
        Some(value) => {
            let number = value
                .as_i64()
                .filter(|n| (min..=max).contains(n))
                .and_then(|n| i32::try_from(n).ok());
            if number.is_none() {
                errors.push(FieldError::new(&field, "INVALID"));
            }
            number
        }
    }
}

fn parse_op(index: usize, item: &Value, errors: &mut Vec<FieldError>) -> Option<Op> {
    let Some(map) = item.as_object() else {
        errors.push(FieldError::new(&format!("ops[{index}]"), "INVALID"));
        return None;
    };
    let id_field = format!("ops[{index}].op_id");
    let id = match map.get("op_id") {
        None => {
            errors.push(FieldError::new(&id_field, "REQUIRED"));
            None
        }
        Some(value) => {
            let id = value.as_str().and_then(|text| Uuid::parse_str(text).ok());
            if id.is_none() {
                errors.push(FieldError::new(&id_field, "INVALID"));
            }
            id
        }
    };
    let kind = match map.get("op").and_then(Value::as_str) {
        Some("set_answer") => {
            op_errors(index, map, &["op", "op_id", "question", "accepted"], errors);
            let question = int_field(index, map, "question", 1, i64::from(i32::MAX), errors);
            let accepted = parse_accepted(index, map, errors);
            Some(OpKind::SetAnswer {
                question: question?,
                accepted: accepted?,
            })
        }
        Some("clear_flag") => {
            op_errors(index, map, &["op", "op_id", "question", "flag"], errors);
            let question = int_field(index, map, "question", 1, i64::from(i32::MAX), errors);
            let flag = match map.get("flag").and_then(Value::as_str) {
                Some(flag) if !flag.is_empty() && flag.chars().count() <= MAX_FLAG_CHARS => {
                    Some(flag.to_owned())
                }
                _ => {
                    errors.push(FieldError::new(&format!("ops[{index}].flag"), "INVALID"));
                    None
                }
            };
            Some(OpKind::ClearFlag {
                question: question?,
                flag: flag?,
            })
        }
        Some("set_audio_cut") => {
            op_errors(
                index,
                map,
                &["op", "op_id", "part", "start_ms", "end_ms"],
                errors,
            );
            let part = int_field(index, map, "part", 1, 4, errors);
            let start_ms = int_field(index, map, "start_ms", 0, i64::from(i32::MAX), errors);
            let end_ms = int_field(index, map, "end_ms", 0, i64::from(i32::MAX), errors);
            Some(OpKind::SetAudioCut {
                part: part?,
                start_ms: start_ms?,
                end_ms: end_ms?,
            })
        }
        Some("insert_silence") => {
            op_errors(
                index,
                map,
                &["op", "op_id", "part", "at_ms", "duration_ms"],
                errors,
            );
            let part = int_field(index, map, "part", 1, 4, errors);
            let at_ms = int_field(index, map, "at_ms", 0, i64::from(i32::MAX), errors);
            let duration_ms = int_field(index, map, "duration_ms", 0, i64::from(i32::MAX), errors);
            Some(OpKind::InsertSilence {
                part: part?,
                at_ms: at_ms?,
                duration_ms: duration_ms?,
            })
        }
        Some("dismiss_hint") => {
            op_errors(index, map, &["op", "op_id", "part", "code"], errors);
            let part = int_field(index, map, "part", 1, 4, errors);
            let code = match map.get("code").and_then(Value::as_str) {
                Some(NO_READING_TIME) => Some(NO_READING_TIME.to_owned()),
                Some(_) => {
                    errors.push(FieldError::new(&format!("ops[{index}].code"), "INVALID"));
                    None
                }
                None => {
                    let code = if map.contains_key("code") {
                        "INVALID"
                    } else {
                        "REQUIRED"
                    };
                    errors.push(FieldError::new(&format!("ops[{index}].code"), code));
                    None
                }
            };
            Some(OpKind::DismissHint {
                part: part?,
                code: code?,
            })
        }
        _ => {
            errors.push(FieldError::new(&format!("ops[{index}].op"), "UNKNOWN_OP"));
            None
        }
    };
    Some(Op {
        id: id?,
        kind: kind?,
    })
}

fn parse_accepted(
    index: usize,
    map: &Map<String, Value>,
    errors: &mut Vec<FieldError>,
) -> Option<Vec<String>> {
    let field = format!("ops[{index}].accepted");
    let Some(Value::Array(items)) = map.get("accepted") else {
        let code = if map.contains_key("accepted") {
            "INVALID"
        } else {
            "REQUIRED"
        };
        errors.push(FieldError::new(&field, code));
        return None;
    };
    let accepted: Option<Vec<String>> = items
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect();
    let Some(accepted) = accepted else {
        errors.push(FieldError::new(&field, "INVALID"));
        return None;
    };
    if let Some(code) = variants_error(&accepted) {
        errors.push(FieldError::new(&field, code));
        return None;
    }
    Some(accepted)
}

fn parse_ops(bytes: &[u8]) -> ApiResult<Vec<Op>> {
    let map = parse_object(bytes, &["ops"])?;
    let list = match map.get("ops") {
        Some(Value::Array(list)) if (1..=MAX_OPS_PER_REQUEST).contains(&list.len()) => list,
        Some(_) => return Err(invalid_body("ops", "INVALID")),
        None => return Err(invalid_body("ops", "REQUIRED")),
    };
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ops = Vec::new();
    for (index, item) in list.iter().enumerate() {
        let op = parse_op(index, item, &mut errors);
        if let Some(op) = op {
            if seen.insert(op.id) {
                ops.push(op);
            } else {
                errors.push(FieldError::new(
                    &format!("ops[{index}].op_id"),
                    "DUPLICATE_OP",
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(ops)
    } else {
        Err(problems::operations(errors))
    }
}

fn invalid_body(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

pub async fn edit_section(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path((import_id, skill)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let skill = parse_skill(&skill)?;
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
        let if_match = headers
            .get(header::IF_MATCH)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| ApiError::from(Problem::bad_request("If-Match is required.")))?;
        let if_match = parse_revision(if_match);
        let ops = parse_ops(&bytes)?;
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let mut tx = state.pool.begin().await?;
        let request = EditRequest {
            owner,
            import_id: id,
            skill,
            if_match,
            ops: &ops,
        };
        let applied = sections::apply_ops(&mut tx, &state.pool, ctx, request).await?;
        tx.commit().await?;
        preview_reply(&state, owner, applied.version_id).await
    })
    .await
}

pub async fn undo_section(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path((import_id, skill)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let skill = parse_skill(&skill)?;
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
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let mut tx = state.pool.begin().await?;
        let applied = sections::undo(&mut tx, ctx, owner, id, skill).await?;
        tx.commit().await?;
        preview_reply(&state, owner, applied.version_id).await
    })
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn id(n: u128) -> String {
        Uuid::from_u128(n).to_string()
    }

    #[test]
    fn revisions_are_read_with_or_without_the_weak_mark() {
        assert_eq!(parse_revision("W/\"7\""), Some(7));
        assert_eq!(parse_revision("\"7\""), Some(7));
        assert_eq!(parse_revision(" 7 "), Some(7));
        assert_eq!(parse_revision("W/\"x\""), None);
        assert_eq!(parse_revision(""), None);
        assert_eq!(etag(7), "W/\"7\"");
    }

    #[test]
    fn f01_r03_ops_are_read_in_order() {
        let body = json!({"ops": [
            {"op": "set_answer", "op_id": id(1), "question": 12, "accepted": ["library"]},
            {"op": "clear_flag", "op_id": id(2), "question": 12, "flag": "NEEDS_CHECK_OCR"},
            {"op": "set_audio_cut", "op_id": id(3), "part": 1, "start_ms": 5000, "end_ms": 600000},
            {"op": "insert_silence", "op_id": id(4), "part": 1, "at_ms": 3, "duration_ms": 4},
            {"op": "dismiss_hint", "op_id": id(5), "part": 2, "code": "NO_READING_TIME"},
        ]});
        let ops = parse_ops(body.to_string().as_bytes()).unwrap();
        assert_eq!(ops.len(), 5);
        assert_eq!(
            ops[4].kind,
            OpKind::DismissHint {
                part: 2,
                code: "NO_READING_TIME".to_owned()
            }
        );
        assert_eq!(
            ops[2].kind,
            OpKind::SetAudioCut {
                part: 1,
                start_ms: 5000,
                end_ms: 600_000
            }
        );
        assert_eq!(
            ops[3].kind,
            OpKind::InsertSilence {
                part: 1,
                at_ms: 3,
                duration_ms: 4
            }
        );
    }

    #[test]
    fn f01_r03_a_bad_op_names_its_index_and_field() {
        let body = json!({"ops": [
            {"op": "set_answer", "op_id": id(1), "question": 1, "accepted": ["x"]},
            {"op": "nope", "op_id": id(2)},
        ]});
        let error = parse_ops(body.to_string().as_bytes()).unwrap_err();
        assert_eq!(error.0.status, 422);
        assert_eq!(error.0.code, "UNKNOWN_OP");
        assert_eq!(error.0.errors[0].field, "ops[1].op");

        let many = vec!["a".to_owned(); 21];
        let body = json!({"ops": [
            {"op": "set_answer", "op_id": id(1), "question": 1, "accepted": many},
        ]});
        let error = parse_ops(body.to_string().as_bytes()).unwrap_err();
        assert_eq!(error.0.code, "VALIDATION_FAILED");
        assert_eq!(error.0.errors[0].field, "ops[0].accepted");
        assert_eq!(error.0.errors[0].code, "TOO_MANY_VARIANTS");
    }

    #[test]
    fn f01_r03_the_same_op_id_twice_is_a_duplicate() {
        let body = json!({"ops": [
            {"op": "clear_flag", "op_id": id(1), "question": 1, "flag": "A"},
            {"op": "clear_flag", "op_id": id(1), "question": 2, "flag": "A"},
        ]});
        let error = parse_ops(body.to_string().as_bytes()).unwrap_err();
        assert_eq!(error.0.code, "DUPLICATE_OP");
        assert_eq!(error.0.errors[0].field, "ops[1].op_id");
    }

    #[test]
    fn the_list_of_ops_has_one_to_one_hundred_items() {
        assert_eq!(parse_ops(br#"{"ops": []}"#).unwrap_err().0.status, 422);
        assert_eq!(parse_ops(br#"{}"#).unwrap_err().0.status, 422);
        assert_eq!(parse_ops(br#"{"ops": 1}"#).unwrap_err().0.status, 422);
        assert_eq!(
            parse_ops(br#"{"ops": [], "x": 1}"#).unwrap_err().0.status,
            422
        );
        let many: Vec<Value> = (0..101u128)
            .map(|n| json!({"op": "clear_flag", "op_id": id(n), "question": 1, "flag": "A"}))
            .collect();
        let body = json!({"ops": many});
        assert_eq!(
            parse_ops(body.to_string().as_bytes()).unwrap_err().0.status,
            422
        );
    }
}
