//! The review queue of moderators and administrators, and taking a shared test down (F14-R01,
//! F14-R06, F11-R03). No answer of these calls names a reporter.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::audit::{self, Actor, Code, Entry, Fields, Value as Kept};
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::body::{FieldReader, parse_id, parse_object, query_pairs, read_body};
use super::caller::StaffCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Call, Reply, run};
use super::paging::{DEFAULT_LIMIT, bad_query, encode_cursor, parse_cursor, parse_limit};
use super::reports::clean_text;
use super::sections::preview_body;
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::limits::{AUDIO_LINK_TTL, PAGE_LINK_TTL};
use crate::domain::review::{ItemKind, MAX_REASON_CHARS, MAX_SEEN_VERSIONS, Verdict};
use crate::store::Ctx;
use crate::store::imports::ImportEnv;
use crate::store::review_queue::{self, ItemRow, Position};
use crate::store::reviews::{self, ClaimError, DecideError, Decision, TakedownError};
use crate::store::tree::load_section_version;

impl From<ClaimError> for ApiError {
    fn from(error: ClaimError) -> Self {
        match error {
            ClaimError::NotFound => Self::not_found(),
            ClaimError::AlreadyClaimed => Self::new(
                StatusCode::CONFLICT,
                "ALREADY_CLAIMED",
                "Another moderator is looking at this item.",
            ),
            ClaimError::AlreadyDecided => already_decided(),
            ClaimError::Database(error) => Self::from(error),
        }
    }
}

impl From<DecideError> for ApiError {
    fn from(error: DecideError) -> Self {
        match error {
            DecideError::NotFound => Self::not_found(),
            DecideError::AlreadyDecided => already_decided(),
            DecideError::NotClaimed => {
                Self::new(StatusCode::CONFLICT, "NOT_CLAIMED", "Claim the item first.")
            }
            DecideError::ReturnNotAllowed => invalid("decision", "INVALID"),
            DecideError::VersionsRequired => invalid("seen_version_ids", "REQUIRED"),
            DecideError::ContentChanged => Self::new(
                StatusCode::CONFLICT,
                "CONTENT_CHANGED",
                "The test changed; read it again.",
            ),
            DecideError::Database(error) => Self::from(error),
            DecideError::Event(error) => Self::from(error),
        }
    }
}

impl From<TakedownError> for ApiError {
    fn from(error: TakedownError) -> Self {
        match error {
            TakedownError::NotFound => Self::not_found(),
            TakedownError::Database(error) => Self::from(error),
            TakedownError::Event(error) => Self::from(error),
        }
    }
}

fn already_decided() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "ALREADY_DECIDED",
        "This item is already closed.",
    )
}

fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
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

fn item_json(item: &ItemRow, moderator: Uuid, now: OffsetDateTime) -> Value {
    let claimed_until = item.claimed_until.filter(|until| *until > now);
    let claimed_by_me = claimed_until.is_some() && item.claimed_by == Some(moderator);
    json!({
        "id": item.id,
        "kind": item.kind,
        "priority": item.priority,
        "test_id": item.test_id,
        "test_title": item.test_title,
        "target_type": item.target_type,
        "target_id": item.target_id,
        "report_count": item.report_count,
        "reasons": item.reasons,
        "claimed_until": claimed_until.map(rfc3339),
        "claimed_by_me": claimed_by_me,
        "claimed_by_other": claimed_until.is_some() && !claimed_by_me,
        "created_at": rfc3339(item.created_at),
    })
}

fn parse_position(cursor: &str) -> ApiResult<Position> {
    let (priority, rest) = cursor.split_once('.').ok_or_else(bad_query)?;
    let priority = priority.parse().map_err(|_| bad_query())?;
    let (at, id) = parse_cursor(rest)?;
    Ok((priority, at, id))
}

/// `GET /api/v1/admin/content/queue`
pub async fn list_review_queue(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let mut limit = DEFAULT_LIMIT;
    let mut after = None;
    let mut kind = None;
    for (name, value) in query_pairs(&uri) {
        match name.as_str() {
            "kind" => kind = Some(ItemKind::parse(&value).ok_or_else(bad_query)?),
            "limit" => limit = parse_limit(&value)?,
            "cursor" => after = Some(parse_position(&value)?),
            _ => {}
        }
    }
    let rows = review_queue::list(&state.pool, kind, limit, after).await?;
    let wanted = usize::try_from(limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > wanted;
    let shown: Vec<ItemRow> = rows.into_iter().take(wanted).collect();
    let next_cursor = shown
        .last()
        .filter(|_| has_more)
        .map(|row| format!("{}.{}", row.priority, encode_cursor(row.created_at, row.id)));
    let now = state.clock.now();
    let items: Vec<Value> = shown
        .iter()
        .map(|row| item_json(row, caller.user_id, now))
        .collect();
    let body = json!({"items": items, "next_cursor": next_cursor, "has_more": has_more});
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

async fn media_link(
    state: &AppState,
    kind: &str,
    label: String,
    key: &str,
    ttl: StdDuration,
) -> ApiResult<Value> {
    let url = state.objects.presign_get(key, ttl).await?;
    let lifetime = Duration::seconds(i64::try_from(ttl.as_secs()).unwrap_or(0));
    Ok(json!({
        "kind": kind,
        "label": label,
        "url": url,
        "expires_at": rfc3339(state.clock.now() + lifetime),
    }))
}

async fn media(state: &AppState, item: &ItemRow, version_ids: &[Uuid]) -> ApiResult<Vec<Value>> {
    let mut links = Vec::new();
    for (part, position, key) in
        review_queue::audio(&state.pool, item.owner_id, version_ids).await?
    {
        let label = if position == 1 {
            format!("part-{part}")
        } else {
            format!("part-{part}-{position}")
        };
        links.push(media_link(state, "audio", label, &key, AUDIO_LINK_TTL).await?);
    }
    let pages = review_queue::pages(&state.pool, item.owner_id, item.test_id).await?;
    for (number, key) in (1..).zip(pages) {
        let label = format!("page-{number}");
        links.push(media_link(state, "page", label, &key, PAGE_LINK_TTL).await?);
    }
    Ok(links)
}

/// `GET /api/v1/admin/content/queue/{item_id}`
pub async fn get_review_item(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    Path(item_id): Path<String>,
) -> ApiResult<Response> {
    let id = parse_id(&item_id)?;
    let item = review_queue::get(&state.pool, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let reports: Vec<Value> = review_queue::reports(&state.pool, id)
        .await?
        .into_iter()
        .map(|report| {
            json!({
                "reason": report.reason,
                "detail": report.detail,
                "suggested_accepted": report.suggested,
                "created_at": rfc3339(report.created_at),
            })
        })
        .collect();
    let mut sections = Vec::new();
    let mut version_ids = Vec::new();
    for (section_id, skill, version_id) in review_queue::sections(&state.pool, item.test_id).await?
    {
        let tree = load_section_version(&state.pool, item.owner_id, version_id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        sections.push(json!({
            "section_id": section_id,
            "skill": skill,
            "version_id": version_id,
            "preview": preview_body(&state, &tree).await?,
        }));
        version_ids.push(version_id);
    }
    let mut body = item_json(&item, caller.user_id, state.clock.now());
    body["reports"] = Value::Array(reports);
    body["sections"] = Value::Array(sections);
    body["media"] = Value::Array(media(&state, &item, &version_ids).await?);
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

/// `POST /api/v1/admin/content/queue/{item_id}/claim`
pub async fn claim_review_item(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    Path(item_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let moderator = caller.user_id;
    let call = Call {
        scope: moderator,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &[],
    };
    run(&state, call, || async {
        let id = parse_id(&item_id)?;
        let until = reviews::claim(&state.pool, state.clock.now(), moderator, id).await?;
        Ok(Reply::json(
            StatusCode::OK,
            json!({"claimed_until": rfc3339(until)}),
        ))
    })
    .await
}

struct Change<'a> {
    action: &'static str,
    target_type: &'static str,
    target_id: Uuid,
    before: Fields,
    after: Fields,
    reason: Option<&'a str>,
}

async fn audit_change(
    tx: &mut Transaction<'_, Postgres>,
    state: &AppState,
    caller: StaffCaller,
    change: Change<'_>,
) -> ApiResult<()> {
    let entry = Entry {
        actor: Actor::Person {
            id: caller.user_id,
            role: caller.role,
        },
        action: change.action,
        target_type: change.target_type,
        target_id: Code::from(change.target_id),
        before: change.before,
        after: change.after,
        reason: change.reason.map(str::to_owned),
    };
    audit::record(tx, state.ids.next_id(), state.clock.now(), &entry).await?;
    Ok(())
}

fn named(name: &'static str, text: &str) -> Fields {
    Code::new(text)
        .map(|code| (name, Kept::Code(code)))
        .into_iter()
        .collect()
}

fn withdrawal(action: &'static str, test_id: Uuid, was_withdrawn: bool) -> Change<'static> {
    Change {
        action,
        target_type: "test",
        target_id: test_id,
        before: vec![("withdrawn", Kept::Bool(was_withdrawn))],
        after: vec![("withdrawn", Kept::Bool(!was_withdrawn))],
        reason: None,
    }
}

struct DecisionBody {
    verdict: Verdict,
    reason: Option<String>,
    seen_version_ids: Option<Vec<Uuid>>,
}

fn parse_seen(map: &Map<String, Value>, reader: &mut FieldReader) -> Option<Vec<Uuid>> {
    let value = map.get("seen_version_ids")?;
    let ids = value
        .as_array()
        .filter(|list| list.len() <= MAX_SEEN_VERSIONS)
        .and_then(|list| {
            list.iter()
                .map(|item| item.as_str().and_then(|text| Uuid::parse_str(text).ok()))
                .collect::<Option<Vec<Uuid>>>()
        });
    if ids.is_none() {
        reader.invalid("seen_version_ids");
    }
    ids
}

fn parse_decision(bytes: &[u8]) -> ApiResult<DecisionBody> {
    let map = parse_object(bytes, &["decision", "reason", "seen_version_ids"])?;
    let mut reader = FieldReader::new();
    let verdict = match reader.string(&map, "decision") {
        Some("approve") => Some(Verdict::Approve),
        Some("return") => Some(Verdict::Return),
        Some("reject") => Some(Verdict::Reject),
        Some("approve_edited") => return Err(problems::not_available("decision")),
        Some(_) => {
            reader.invalid("decision");
            None
        }
        None => None,
    };
    let reason = map.get("reason").and_then(|value| {
        let text = clean_text(value, MAX_REASON_CHARS);
        if text.is_none() {
            reader.invalid("reason");
        }
        text.filter(|text| !text.is_empty())
    });
    let needs_reason = matches!(verdict, Some(Verdict::Return | Verdict::Reject));
    if needs_reason && reason.is_none() {
        reader.extend(vec![FieldError::new("reason", "REQUIRED")]);
    }
    let seen_version_ids = parse_seen(&map, &mut reader);
    reader.finish()?;
    let verdict = verdict.ok_or_else(|| invalid("decision", "INVALID"))?;
    Ok(DecisionBody {
        verdict,
        reason,
        seen_version_ids,
    })
}

/// `POST /api/v1/admin/content/queue/{item_id}/decision`
pub async fn decide_review_item(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    Path(item_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let moderator = caller.user_id;
    let call = Call {
        scope: moderator,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let id = parse_id(&item_id)?;
        let request = parse_decision(&bytes)?;
        let mut tx = state.pool.begin().await?;
        let decision = Decision {
            moderator,
            item_id: id,
            verdict: request.verdict,
            reason: request.reason.as_deref(),
            seen_version_ids: request.seen_version_ids.as_deref(),
        };
        let (kind, test_id) = reviews::decide(&mut tx, env(&state), decision).await?;
        let mut after = named("state", request.verdict.state());
        after.extend(named("kind", kind.as_str()));
        after.push(("test_id", Kept::Id(test_id)));
        let change = Change {
            action: "content.review_decision",
            target_type: "review_item",
            target_id: id,
            before: named("state", "open"),
            after,
            reason: request.reason.as_deref(),
        };
        audit_change(&mut tx, &state, caller, change).await?;
        tx.commit().await?;
        Ok(Reply::json(
            StatusCode::OK,
            json!({"item_id": id, "state": request.verdict.state()}),
        ))
    })
    .await
}

fn parse_takedown(bytes: &[u8]) -> ApiResult<String> {
    let map = parse_object(bytes, &["reason"])?;
    match map.get("reason") {
        None => Err(invalid("reason", "REQUIRED")),
        Some(value) => clean_text(value, MAX_REASON_CHARS)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| invalid("reason", "INVALID")),
    }
}

/// `POST /api/v1/admin/content/tests/{test_id}/takedown`
pub async fn take_down_test(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    Path(test_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let moderator = caller.user_id;
    let call = Call {
        scope: moderator,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let id = parse_id(&test_id)?;
        let reason = parse_takedown(&bytes)?;
        let mut tx = state.pool.begin().await?;
        if reviews::take_down(&mut tx, env(&state), moderator, id, &reason).await? {
            let change = Change {
                reason: Some(&reason),
                ..withdrawal("content.test_takedown", id, false)
            };
            audit_change(&mut tx, &state, caller, change).await?;
        }
        tx.commit().await?;
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    })
    .await
}

/// `POST /api/v1/admin/content/tests/{test_id}/restore`
pub async fn reinstate_test(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    Path(test_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let moderator = caller.user_id;
    let call = Call {
        scope: moderator,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &[],
    };
    run(&state, call, || async {
        let id = parse_id(&test_id)?;
        let mut tx = state.pool.begin().await?;
        if reviews::reinstate(&mut tx, env(&state), moderator, id).await? {
            let change = withdrawal("content.test_reinstate", id, true);
            audit_change(&mut tx, &state, caller, change).await?;
        }
        tx.commit().await?;
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    })
    .await
}

/// `GET /api/v1/admin/audit/content`
pub async fn list_audit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    audit::serve(
        &state.pool,
        &state.internal_key,
        state.clock.now(),
        &headers,
        &uri,
    )
    .await
}
