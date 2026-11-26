//! `createUpload`, `getUpload`, `completeUpload` and `cancelUpload`.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::problem::Problem;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Reply, require_key};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::filetype::{allowed_for, detect, extension_of};
use crate::domain::limits::{
    HEAD_BYTES, MAX_OPEN_UPLOADS, MAX_PARTS, OPEN_UPLOADS_RETRY_AFTER_SECS, PART_LINK_TTL,
    UPLOAD_TTL, max_bytes, part_count,
};
use crate::domain::parts::{PartsCheck, Requested, check_parts};
use crate::domain::text::clean_file_name;
use crate::store::files::{self, NewFile};
use crate::store::objects::{DonePart, ObjectError};
use crate::store::uploads::{self, NewUpload, UploadRow, UploadState};

struct CreateRequest {
    filename: String,
    size_bytes: u64,
    sha256: String,
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn parse_create(bytes: &[u8]) -> ApiResult<CreateRequest> {
    let map = parse_object(bytes, &["filename", "size_bytes", "sha256", "purpose"])?;
    let mut reader = FieldReader::new();
    let filename = reader.string(&map, "filename").map(clean_file_name);
    let size = reader.integer(&map, "size_bytes");
    let sha256 = reader.string(&map, "sha256").map(str::to_owned);
    let purpose = reader.string(&map, "purpose");
    if filename.as_ref().is_some_and(String::is_empty) {
        reader.invalid("filename");
    }
    if size.is_some_and(|size| size < 1) {
        reader.invalid("size_bytes");
    }
    if sha256.as_deref().is_some_and(|hash| !is_sha256(hash)) {
        reader.invalid("sha256");
    }
    if purpose.is_some_and(|purpose| purpose != "import") {
        reader.invalid("purpose");
    }
    reader.finish()?;
    match (filename, size.and_then(|n| u64::try_from(n).ok()), sha256) {
        (Some(filename), Some(size_bytes), Some(sha256)) => Ok(CreateRequest {
            filename,
            size_bytes,
            sha256,
        }),
        _ => Err(ApiError::from(Problem::bad_request(
            "The body is not valid.",
        ))),
    }
}

fn store_key(owner: Uuid, upload: Uuid) -> String {
    format!("uploads/{owner}/{upload}")
}

fn db_number<T: TryFrom<u64>>(value: u64) -> ApiResult<T> {
    T::try_from(value).map_err(|_| ApiError::from(Problem::internal()))
}

/// `201` with one fresh link per part. Links live one hour; the upload itself 24 hours.
async fn respond_with_links(state: &AppState, row: &UploadRow) -> ApiResult<Response> {
    let upload_id = row
        .s3_upload_id
        .as_deref()
        .ok_or_else(|| ApiError::from(Problem::internal()))?;
    let mut parts = Vec::new();
    for n in 1..=row.part_count {
        let url = state
            .objects
            .presign_part(&row.object_key, upload_id, n, PART_LINK_TTL)
            .await?;
        parts.push(json!({"n": n, "url": url}));
    }
    Ok(Reply::json(
        StatusCode::CREATED,
        json!({
            "upload_id": row.id,
            "part_size_bytes": row.part_size_bytes,
            "parts": parts,
            "expires_at": rfc3339(row.expires_at),
        }),
    )
    .into_response())
}

async fn abort_quietly(state: &AppState, row: &UploadRow) {
    let Some(upload_id) = row.s3_upload_id.as_deref() else {
        return;
    };
    match state
        .objects
        .abort_multipart(&row.object_key, upload_id)
        .await
    {
        Ok(()) | Err(ObjectError::NoSuchUpload) => {}
        Err(error) => tracing::warn!(error = %error, "cannot abort a multipart upload"),
    }
}

/// An open upload that ran out: its multipart is aborted and the row is closed.
async fn cancel_expired(state: &AppState, row: &UploadRow) -> ApiResult<()> {
    abort_quietly(state, row).await;
    let mut tx = state.pool.begin().await?;
    uploads::set_state(
        &mut tx,
        row.id,
        UploadState::Cancelled,
        None,
        state.clock.now(),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn create_upload(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let bytes = read_body(body).await?;
    let request = parse_create(&bytes)?;
    let owner = caller.user_id;
    let (kind, _) =
        allowed_for(extension_of(&request.filename)).ok_or_else(problems::unsupported_file_type)?;
    if request.size_bytes > max_bytes(kind) {
        return Err(problems::file_too_large());
    }
    let size: i64 = db_number(request.size_bytes)?;
    let now = state.clock.now();

    if let Some(existing) =
        uploads::find_open_same_file(&state.pool, owner, &request.sha256, size).await?
    {
        if existing.is_live(now) {
            return respond_with_links(&state, &existing).await;
        }
        cancel_expired(&state, &existing).await?;
    }
    if uploads::count_live(&state.pool, owner, now).await? >= MAX_OPEN_UPLOADS {
        return Err(problems::too_many_open_uploads(
            OPEN_UPLOADS_RETRY_AFTER_SECS,
        ));
    }

    let part_size = state.part_size_bytes;
    let count = part_count(request.size_bytes, part_size);
    if count > MAX_PARTS {
        return Err(problems::file_too_large());
    }
    let upload_id = state.ids.next_id();
    let object_key = store_key(owner, upload_id);
    let s3_upload_id = state.objects.create_multipart(&object_key).await?;
    let new_row = NewUpload {
        id: upload_id,
        owner_id: owner,
        filename: &request.filename,
        kind,
        size_bytes: size,
        sha256: &request.sha256,
        part_size_bytes: db_number(part_size)?,
        part_count: db_number(count)?,
        object_key: &object_key,
        s3_upload_id: &s3_upload_id,
        expires_at: now + UPLOAD_TTL,
    };
    let created = UploadRow {
        id: upload_id,
        owner_id: owner,
        filename: request.filename.clone(),
        kind,
        size_bytes: size,
        sha256: request.sha256.clone(),
        part_size_bytes: new_row.part_size_bytes,
        part_count: new_row.part_count,
        object_key: object_key.clone(),
        s3_upload_id: Some(s3_upload_id.clone()),
        state: UploadState::Open,
        file_id: None,
        expires_at: new_row.expires_at,
    };

    let mut tx = state.pool.begin().await?;
    uploads::lock_owner(&mut tx, owner).await?;
    if let Some(other) =
        uploads::find_open_same_file_in(&mut tx, owner, &request.sha256, size).await?
    {
        if other.is_live(now) {
            drop(tx);
            abort_quietly(&state, &created).await;
            return respond_with_links(&state, &other).await;
        }
        uploads::set_state(&mut tx, other.id, UploadState::Cancelled, None, now).await?;
    }
    if uploads::count_live(&mut *tx, owner, now).await? >= MAX_OPEN_UPLOADS {
        drop(tx);
        abort_quietly(&state, &created).await;
        return Err(problems::too_many_open_uploads(
            OPEN_UPLOADS_RETRY_AFTER_SECS,
        ));
    }
    if let Err(error) = uploads::insert(&mut tx, &new_row, now).await {
        drop(tx);
        abort_quietly(&state, &created).await;
        return Err(error.into());
    }
    tx.commit().await?;
    respond_with_links(&state, &created).await
}

pub async fn get_upload(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(upload_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&upload_id)?;
    let row = uploads::get_owned(&state.pool, caller.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let now = state.clock.now();
    let (name, parts_done): (&str, Vec<i32>) = match row.state {
        UploadState::Complete => ("complete", (1..=row.part_count).collect()),
        UploadState::Open if row.is_live(now) => {
            let held = match row.s3_upload_id.as_deref() {
                Some(upload_id) => {
                    match state.objects.list_parts(&row.object_key, upload_id).await {
                        Ok(parts) => parts,
                        Err(ObjectError::NoSuchUpload) => Vec::new(),
                        Err(error) => return Err(error.into()),
                    }
                }
                None => Vec::new(),
            };
            let mut numbers: Vec<i32> = held.iter().map(|part| part.n).collect();
            numbers.sort_unstable();
            ("open", numbers)
        }
        _ => ("cancelled", Vec::new()),
    };
    Ok(Reply::json(
        StatusCode::OK,
        json!({
            "upload_id": row.id,
            "state": name,
            "part_size_bytes": row.part_size_bytes,
            "parts_done": parts_done,
            "expires_at": rfc3339(row.expires_at),
        }),
    )
    .into_response())
}

fn parse_complete(bytes: &[u8]) -> ApiResult<Vec<Requested>> {
    let map = parse_object(bytes, &["etags"])?;
    let mut reader = FieldReader::new();
    let items = reader.array(&map, "etags");
    let mut requested = Vec::new();
    for (index, item) in items.into_iter().flatten().enumerate() {
        let field = format!("etags[{index}]");
        let n = item.get("n").and_then(Value::as_i64);
        let etag = item.get("etag").and_then(Value::as_str);
        match (n, etag) {
            (Some(n), Some(etag)) if !etag.is_empty() && etag.len() <= 200 => {
                requested.push(Requested {
                    n,
                    etag: etag.to_owned(),
                });
            }
            _ => reader.invalid(&field),
        }
    }
    reader.finish()?;
    Ok(requested)
}

fn uploaded_file(file: &files::FileRow) -> Reply {
    let mut body = json!({"file_id": file.id, "kind": file.kind.as_str()});
    if let (Some(pages), Value::Object(map)) = (file.pages, &mut body) {
        map.insert("pages".to_owned(), json!(pages));
    }
    if let (Some(duration), Value::Object(map)) = (file.duration_ms, &mut body) {
        map.insert("duration_ms".to_owned(), json!(duration));
    }
    Reply::json(StatusCode::OK, body)
}

pub async fn complete_upload(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(upload_id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let id = parse_id(&upload_id)?;
    let bytes = read_body(body).await?;
    let requested = parse_complete(&bytes)?;
    let owner = caller.user_id;
    let now = state.clock.now();

    let mut tx = state.pool.begin().await?;
    let row = uploads::lock_owned(&mut tx, owner, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    match row.state {
        UploadState::Complete => {
            let file = match row.file_id {
                Some(file_id) => files::get_owned_in(&mut tx, owner, file_id).await?,
                None => None,
            };
            return file
                .map(|file| uploaded_file(&file).into_response())
                .ok_or_else(ApiError::not_found);
        }
        UploadState::Cancelled | UploadState::Rejected => return Err(ApiError::not_found()),
        UploadState::Open if row.expires_at <= now => return Err(ApiError::not_found()),
        UploadState::Open => {}
    }
    let s3_upload_id = row
        .s3_upload_id
        .clone()
        .ok_or_else(|| ApiError::from(Problem::internal()))?;

    let held = match state
        .objects
        .list_parts(&row.object_key, &s3_upload_id)
        .await
    {
        Ok(parts) => Some(parts),
        Err(ObjectError::NoSuchUpload) => None,
        Err(error) => return Err(error.into()),
    };
    let head = match held {
        Some(held) => {
            let size = u64::try_from(row.size_bytes).unwrap_or(0);
            let part_size = u64::try_from(row.part_size_bytes).unwrap_or(0);
            match check_parts(row.part_count, part_size, size, &requested, &held) {
                PartsCheck::BadRequest(errors) => {
                    return Err(ApiError::from(Problem::validation(errors)));
                }
                PartsCheck::Missing(numbers) => return Err(problems::parts_missing(&numbers)),
                PartsCheck::SizeMismatch => {
                    abort_quietly(&state, &row).await;
                    uploads::set_state(
                        &mut tx,
                        id,
                        UploadState::Rejected,
                        Some("FILE_CORRUPT"),
                        now,
                    )
                    .await?;
                    tx.commit().await?;
                    return Err(problems::file_corrupt());
                }
                PartsCheck::Ready(parts) => {
                    let done: Vec<DonePart> = parts
                        .into_iter()
                        .map(|part| DonePart {
                            n: part.n,
                            etag: part.etag,
                        })
                        .collect();
                    state
                        .objects
                        .complete_multipart(&row.object_key, &s3_upload_id, &done)
                        .await?;
                    state.objects.read_head(&row.object_key, HEAD_BYTES).await?
                }
            }
        }
        // The parts were joined by an earlier call that did not finish: look at the object.
        None => match state.objects.read_head(&row.object_key, HEAD_BYTES).await {
            Ok(head) => head,
            Err(ObjectError::NoSuchKey) => {
                uploads::set_state(&mut tx, id, UploadState::Cancelled, None, now).await?;
                tx.commit().await?;
                return Err(ApiError::not_found());
            }
            Err(error) => return Err(error.into()),
        },
    };

    let allowed = allowed_for(extension_of(&row.filename)).map_or(&[][..], |(_, formats)| formats);
    let format = match detect(&head) {
        Some(format) if allowed.contains(&format) => format,
        _ => {
            if let Err(error) = state.objects.delete(&row.object_key).await {
                tracing::warn!(error = %error, "cannot remove a refused object");
            }
            uploads::set_state(
                &mut tx,
                id,
                UploadState::Rejected,
                Some("TYPE_MISMATCH"),
                now,
            )
            .await?;
            tx.commit().await?;
            return Err(problems::type_mismatch());
        }
    };
    let file_id = state.ids.next_id();
    files::insert(
        &mut tx,
        &NewFile {
            id: file_id,
            owner_id: owner,
            kind: format.kind(),
            format,
            original_name: &row.filename,
            size_bytes: row.size_bytes,
            sha256: &row.sha256,
            storage_key: &row.object_key,
        },
        now,
    )
    .await?;
    uploads::mark_complete(&mut tx, id, file_id, format, now).await?;
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"file_id": file_id, "kind": format.kind().as_str()}),
    )
    .into_response())
}

pub async fn cancel_upload(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(upload_id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let id = parse_id(&upload_id)?;
    let owner = caller.user_id;
    let now: OffsetDateTime = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let row = uploads::lock_owned(&mut tx, owner, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    match row.state {
        UploadState::Cancelled | UploadState::Rejected => {}
        UploadState::Open => {
            abort_quietly(&state, &row).await;
            uploads::set_state(&mut tx, id, UploadState::Cancelled, None, now).await?;
        }
        UploadState::Complete => {
            let file_id = row
                .file_id
                .ok_or_else(|| ApiError::from(Problem::internal()))?;
            if files::is_in_use(&mut tx, file_id).await? {
                return Err(problems::in_use());
            }
            match state.objects.delete(&row.object_key).await {
                Ok(()) | Err(ObjectError::NoSuchKey) => {}
                Err(error) => return Err(error.into()),
            }
            files::mark_deleted(&mut tx, owner, file_id, now).await?;
            uploads::set_state(&mut tx, id, UploadState::Cancelled, None, now).await?;
        }
    }
    tx.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT).into_response())
}
