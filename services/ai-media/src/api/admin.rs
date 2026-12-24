//! The admin calls of the AI profiles. Only an administrator gets here; moving a version on,
//! going back and choosing a fallback also need a fresh confirmation. Every write carries an
//! `Idempotency-Key` and answers a repeat with the first answer.

use std::sync::Arc;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use common::audit::{self, Actor, Code, Entry, Fields, Value as Kept};
use common::auth::Role;
use common::problem::{FieldError, Problem};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::caller::AdminCaller;
use super::error::{ApiError, ApiResult, problems};
use super::jobs::{idempotency_key, read_body};
use crate::app::AppState;
use crate::domain::flow::{
    DEFAULT_PERCENT, DEFAULT_SHADOW_LIMIT, MAX_PERCENT, MAX_SHADOW_LIMIT, Refusal, Stage,
};
use crate::domain::kinds::{KINDS, KindInfo, kind_info};
use crate::domain::profile::ProfileError;
use crate::store::admin_views;
use crate::store::flow::{self, FlowError};
use crate::store::idempotency::{self, Claim};
use crate::store::profiles::{self, ProfileStoreError};

/// The task of the path, when it is one that uses an AI profile.
fn known_task(name: &str) -> ApiResult<&'static KindInfo> {
    kind_info(name)
        .filter(|kind| kind.capability.needs_profile())
        .ok_or_else(ApiError::not_found)
}

fn known_version(text: &str) -> ApiResult<u32> {
    text.parse::<u32>()
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(ApiError::not_found)
}

fn invalid(field: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, "INVALID")]))
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> ApiResult<T> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ApiError::from(Problem::bad_request("The body is not valid JSON.")))?;
    serde_json::from_value(value).map_err(|_| invalid("body"))
}

/// The status and title of a refusal.
fn refusal_problem(refusal: Refusal) -> Problem {
    let (status, title) = match refusal {
        Refusal::StageChanged => (StatusCode::CONFLICT, "The version has moved on."),
        Refusal::CandidateInProgress => {
            (StatusCode::CONFLICT, "Another version is being tried out.")
        }
        Refusal::CalibrationRequired => (StatusCode::CONFLICT, "Calibration is needed first."),
        Refusal::ShadowFailed => (StatusCode::CONFLICT, "Every shadow job failed."),
        Refusal::CanaryFailed => (StatusCode::CONFLICT, "Every canary job failed."),
        Refusal::VersionWasActive => (StatusCode::CONFLICT, "The version has been active."),
        Refusal::NothingToGoBack => (StatusCode::CONFLICT, "There is nothing to go back to."),
        Refusal::CapabilityMissing => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "The provider cannot do this task.",
        ),
        Refusal::ConfirmationMismatch => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "The confirmation is not the task name.",
        ),
        Refusal::GradingHasNoFallback => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "A grading task has no fallback.",
        ),
        Refusal::SameAsActive => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "The version is the active one.",
        ),
        Refusal::NoProfile => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "The task has no active profile yet.",
        ),
        Refusal::NeverActive => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "The version was never active.",
        ),
    };
    Problem::new(status, refusal.code(), title)
}

fn refused(refusal: Refusal) -> ApiError {
    ApiError::from(refusal_problem(refusal))
}

fn invalid_profile(error: &ProfileError) -> ApiError {
    match error {
        ProfileError::Field { field, .. } => invalid(field),
        _ => invalid("body"),
    }
}

fn store_error(error: ProfileStoreError) -> ApiError {
    match error {
        ProfileStoreError::Invalid(error) => invalid_profile(&error),
        ProfileStoreError::NoProfile { .. } => refused(Refusal::NoProfile),
        ProfileStoreError::NothingToGoBack { .. } | ProfileStoreError::AlreadyActive { .. } => {
            refused(Refusal::NothingToGoBack)
        }
        ProfileStoreError::UnknownVersion { .. } => ApiError::not_found(),
        // Going back to a draft is a conflict with what the version is, not a wrong field.
        ProfileStoreError::NeverActive { .. } => ApiError::new(
            StatusCode::CONFLICT,
            Refusal::NeverActive.code(),
            "The version was never active.",
        ),
        ProfileStoreError::CalibrationRequired { .. } => refused(Refusal::CalibrationRequired),
        ProfileStoreError::Database(error) => ApiError::from(error),
        ProfileStoreError::Event(error) => ApiError::from(error),
        ProfileStoreError::Unchanged { .. } => ApiError::from(Problem::internal()),
    }
}

fn flow_error(error: FlowError) -> ApiError {
    match error {
        FlowError::Database(error) => ApiError::from(error),
        FlowError::Profile(error) => store_error(error),
        FlowError::Invalid(error) => invalid_profile(&error),
        FlowError::UnknownVersion => ApiError::not_found(),
        FlowError::Refused(refusal) => refused(refusal),
    }
}

/// A stored or new answer as a response; an error is a problem document.
fn answer_of(status: u16, body: &Value) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut response = (status, Json(body)).into_response();
    if status.is_client_error() {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
    }
    response
}

/// A write that has its key: the change and the answer are committed together. Dropping it
/// undoes both.
struct Write {
    transaction: Transaction<'static, Postgres>,
    actor: Uuid,
    key: Uuid,
}

enum Begun {
    Run(Write),
    Repeated(Response),
}

impl Write {
    async fn begin(
        state: &AppState,
        caller: AdminCaller,
        headers: &HeaderMap,
        call: &str,
        body: &[u8],
    ) -> ApiResult<Begun> {
        let key = idempotency_key(headers)?;
        let hash = Sha256::new()
            .chain_update(call.as_bytes())
            .chain_update(b"\n")
            .chain_update(body)
            .finalize();
        let mut transaction = state.pool.begin().await?;
        let claim = idempotency::claim(
            &mut transaction,
            caller.user_id,
            key,
            &hash,
            state.clock.now(),
        )
        .await?;
        match claim {
            Claim::Fresh => Ok(Begun::Run(Self {
                transaction,
                actor: caller.user_id,
                key,
            })),
            Claim::Replay { status, body } => Ok(Begun::Repeated(answer_of(status, &body))),
            Claim::Mismatch => Err(problems::key_reused()),
        }
    }

    async fn answer(mut self, status: StatusCode, body: Value) -> ApiResult<Response> {
        idempotency::record(
            &mut self.transaction,
            self.actor,
            self.key,
            status.as_u16(),
            &body,
        )
        .await?;
        self.transaction.commit().await?;
        Ok(answer_of(status.as_u16(), &body))
    }

    async fn answer_version(
        mut self,
        status: StatusCode,
        task: &str,
        version: u32,
    ) -> ApiResult<Response> {
        let view = admin_views::version(&mut self.transaction, task, version)
            .await?
            .ok_or_else(ApiError::not_found)?;
        self.answer(status, json_of(&view)?).await
    }

    async fn answer_task(mut self, kind: &KindInfo) -> ApiResult<Response> {
        let view = admin_views::task(&mut self.transaction, kind).await?;
        self.answer(StatusCode::OK, json_of(&view)?).await
    }
}

struct Change {
    action: &'static str,
    before: Fields,
    after: Fields,
    reason: Option<String>,
}

impl Write {
    /// The line of the audit log, in the transaction of the change. `version` names the profile
    /// that changed; without it the change is one of the whole task.
    async fn audit(
        &mut self,
        state: &AppState,
        task: &str,
        version: Option<u32>,
        change: Change,
    ) -> ApiResult<()> {
        let (target_type, id) = match version {
            Some(version) => ("ai_profile", format!("{task}:{version}")),
            None => ("ai_task", task.to_owned()),
        };
        let entry = Entry {
            actor: Actor::Person {
                id: self.actor,
                role: Role::Admin,
            },
            action: change.action,
            target_type,
            target_id: Code::new(&id).ok_or_else(|| ApiError::from(Problem::internal()))?,
            before: change.before,
            after: change.after,
            reason: change.reason,
        };
        audit::record(
            &mut self.transaction,
            state.ids.next_id(),
            state.clock.now(),
            &entry,
        )
        .await?;
        Ok(())
    }
}

/// A field whose text is a code; other text is left out of the log.
fn named(name: &'static str, text: &str) -> Fields {
    Code::new(text)
        .map(|code| (name, Kept::Code(code)))
        .into_iter()
        .collect()
}

fn numbered(name: &'static str, number: Option<u32>) -> Fields {
    number
        .map(|number| (name, Kept::Int(i64::from(number))))
        .into_iter()
        .collect()
}

fn json_of<T: serde::Serialize>(value: &T) -> ApiResult<Value> {
    serde_json::to_value(value).map_err(|error| {
        tracing::error!(error = %error, "cannot write an answer");
        ApiError::from(Problem::internal())
    })
}

/// `GET /api/v1/admin/ai/tasks`.
pub async fn list_tasks(
    State(state): State<Arc<AppState>>,
    _caller: AdminCaller,
) -> ApiResult<Response> {
    let mut connection = state.pool.acquire().await?;
    let mut items = Vec::new();
    for kind in KINDS.iter().filter(|kind| kind.capability.needs_profile()) {
        items.push(admin_views::task(&mut connection, kind).await?);
    }
    Ok(Json(json!({"items": items})).into_response())
}

/// `GET /api/v1/admin/ai/tasks/{task}/profiles`.
pub async fn list_profiles(
    State(state): State<Arc<AppState>>,
    _caller: AdminCaller,
    Path(task): Path<String>,
) -> ApiResult<Response> {
    let kind = known_task(&task)?;
    let mut connection = state.pool.acquire().await?;
    let items = admin_views::versions(&mut connection, kind.name).await?;
    Ok(Json(json!({"items": items})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftRequest {
    provider: String,
    model: String,
    prompt_version: u32,
    mode: String,
    #[serde(default)]
    params: Map<String, Value>,
    reason: Option<String>,
}

/// `POST /api/v1/admin/ai/tasks/{task}/profiles`.
pub async fn create_profile(
    State(state): State<Arc<AppState>>,
    caller: AdminCaller,
    Path(task): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let kind = known_task(&task)?;
    let bytes = read_body(body).await?;
    let request: DraftRequest = parse(&bytes)?;
    let call = format!("POST profiles {task}");
    let mut write = match Write::begin(&state, caller, &headers, &call, &bytes).await? {
        Begun::Run(write) => write,
        Begun::Repeated(response) => return Ok(response),
    };
    let mut after = named("provider", &request.provider);
    after.extend(named("model", &request.model));
    after.extend(numbered("prompt_version", Some(request.prompt_version)));
    after.extend(named("mode", &request.mode));
    let change = Change {
        action: "ai.profile_create",
        before: Vec::new(),
        after,
        reason: request.reason.clone(),
    };
    let draft = flow::Draft {
        task: kind.name,
        provider: request.provider,
        model: request.model,
        prompt_version: request.prompt_version,
        mode: request.mode,
        params: request.params,
        reason: request.reason,
    };
    let actor = caller.user_id.to_string();
    let version = flow::create_draft(&mut write.transaction, draft, &actor, state.clock.now())
        .await
        .map_err(flow_error)?;
    write
        .audit(&state, kind.name, Some(version), change)
        .await?;
    write
        .answer_version(StatusCode::CREATED, kind.name, version)
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdvanceRequest {
    expected_stage: String,
    percent: Option<u32>,
    shadow_limit: Option<u32>,
    confirm: Option<String>,
}

/// `POST /api/v1/admin/ai/tasks/{task}/profiles/{version}/advance`.
pub async fn advance(
    State(state): State<Arc<AppState>>,
    caller: AdminCaller,
    Path((task, version)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    caller.require_step_up()?;
    let kind = known_task(&task)?;
    let version = known_version(&version)?;
    let bytes = read_body(body).await?;
    let request: AdvanceRequest = parse(&bytes)?;
    let expected = Stage::parse(&request.expected_stage)
        .filter(|stage| *stage == Stage::Draft || stage.is_candidate())
        .ok_or_else(|| invalid("expected_stage"))?;
    let percent = request.percent.unwrap_or(DEFAULT_PERCENT);
    if !(1..=MAX_PERCENT).contains(&percent) {
        return Err(invalid("percent"));
    }
    let shadow_limit = request.shadow_limit.unwrap_or(DEFAULT_SHADOW_LIMIT);
    if !(1..=MAX_SHADOW_LIMIT).contains(&shadow_limit) {
        return Err(invalid("shadow_limit"));
    }
    let call = format!("POST advance {task} {version}");
    let mut write = match Write::begin(&state, caller, &headers, &call, &bytes).await? {
        Begun::Run(write) => write,
        Begun::Repeated(response) => return Ok(response),
    };
    let actor = caller.user_id.to_string();
    let step = flow::Advance {
        task: kind.name,
        version,
        expected,
        percent,
        shadow_limit,
        confirm: request.confirm.as_deref(),
        actor: &actor,
    };
    let failed = flow::advance(
        &mut write.transaction,
        &step,
        &state.providers,
        state.clock.now(),
    )
    .await
    .map_err(flow_error)?;
    match failed {
        // The line of the failed step stays, so the answer is kept with it.
        Some(refusal) => {
            let problem = refusal_problem(refusal);
            let status = problem.status_code();
            write.answer(status, json_of(&problem)?).await
        }
        None => {
            let change = Change {
                action: "ai.profile_advance",
                before: named("stage", expected.as_str()),
                after: expected
                    .next()
                    .map(|stage| named("stage", stage.as_str()))
                    .unwrap_or_default(),
                reason: None,
            };
            write
                .audit(&state, kind.name, Some(version), change)
                .await?;
            write
                .answer_version(StatusCode::OK, kind.name, version)
                .await
        }
    }
}

/// `POST /api/v1/admin/ai/tasks/{task}/profiles/{version}/discard`.
pub async fn discard(
    State(state): State<Arc<AppState>>,
    caller: AdminCaller,
    Path((task, version)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let kind = known_task(&task)?;
    let version = known_version(&version)?;
    let call = format!("POST discard {task} {version}");
    let mut write = match Write::begin(&state, caller, &headers, &call, &[]).await? {
        Begun::Run(write) => write,
        Begun::Repeated(response) => return Ok(response),
    };
    let actor = caller.user_id.to_string();
    // The same lock as the discard takes, so the stage read here is the one it changes.
    profiles::lock_active(&mut write.transaction, kind.name).await?;
    let stored = i32::try_from(version).map_err(|_| ApiError::not_found())?;
    let stage = flow::stage_of(&mut write.transaction, kind.name, stored).await?;
    let dropped = flow::discard(
        &mut write.transaction,
        kind.name,
        version,
        &actor,
        state.clock.now(),
    )
    .await
    .map_err(flow_error)?;
    if dropped {
        let change = Change {
            action: "ai.profile_discard",
            before: stage
                .map(|stage| named("stage", stage.as_str()))
                .unwrap_or_default(),
            after: named("stage", Stage::Discarded.as_str()),
            reason: None,
        };
        write
            .audit(&state, kind.name, Some(version), change)
            .await?;
    }
    write
        .answer_version(StatusCode::OK, kind.name, version)
        .await
}

/// `GET /api/v1/admin/ai/tasks/{task}/profiles/{version}/impact`.
pub async fn impact(
    State(state): State<Arc<AppState>>,
    _caller: AdminCaller,
    Path((task, version)): Path<(String, String)>,
) -> ApiResult<Response> {
    let kind = known_task(&task)?;
    let version = known_version(&version)?;
    let mut connection = state.pool.acquire().await?;
    let report = admin_views::impact(&mut connection, kind.name, version)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(report).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RollbackRequest {
    to_version: Option<u32>,
    reason: Option<String>,
}

/// `POST /api/v1/admin/ai/tasks/{task}/rollback`.
pub async fn rollback(
    State(state): State<Arc<AppState>>,
    caller: AdminCaller,
    Path(task): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    caller.require_step_up()?;
    let kind = known_task(&task)?;
    let bytes: Bytes = read_body(body).await?;
    let request: RollbackRequest = parse(&bytes)?;
    if request.to_version == Some(0) {
        return Err(invalid("to_version"));
    }
    let call = format!("POST rollback {task}");
    let mut write = match Write::begin(&state, caller, &headers, &call, &bytes).await? {
        Begun::Run(write) => write,
        Begun::Repeated(response) => return Ok(response),
    };
    let actor = caller.user_id.to_string();
    let from = profiles::lock_active(&mut write.transaction, kind.name).await?;
    let target = profiles::rollback_in(
        &mut write.transaction,
        kind.name,
        request.to_version,
        &actor,
        request.reason.as_deref(),
        state.clock.now(),
    )
    .await
    .map_err(store_error)?;
    let change = Change {
        action: "ai.rollback",
        before: numbered("version", from.and_then(|from| u32::try_from(from).ok())),
        after: numbered("version", Some(target.version)),
        reason: request.reason.clone(),
    };
    write.audit(&state, kind.name, None, change).await?;
    write.answer_task(kind).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FallbackRequest {
    /// Must be present; `null` removes the fallback.
    version: Value,
}

/// `PUT /api/v1/admin/ai/tasks/{task}/fallback`.
pub async fn set_fallback(
    State(state): State<Arc<AppState>>,
    caller: AdminCaller,
    Path(task): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    caller.require_step_up()?;
    let kind = known_task(&task)?;
    let bytes = read_body(body).await?;
    let request: FallbackRequest = parse(&bytes)?;
    let version = match &request.version {
        Value::Null => None,
        other => Some(
            other
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .filter(|number| *number >= 1)
                .ok_or_else(|| invalid("version"))?,
        ),
    };
    let call = format!("PUT fallback {task}");
    let mut write = match Write::begin(&state, caller, &headers, &call, &bytes).await? {
        Begun::Run(write) => write,
        Begun::Repeated(response) => return Ok(response),
    };
    let actor = caller.user_id.to_string();
    let previous = flow::set_fallback(
        &mut write.transaction,
        kind.name,
        version,
        &actor,
        state.clock.now(),
    )
    .await
    .map_err(flow_error)?;
    if previous != version {
        let change = Change {
            action: "ai.fallback",
            before: numbered("fallback_version", previous),
            after: numbered("fallback_version", version),
            reason: None,
        };
        write.audit(&state, kind.name, None, change).await?;
    }
    write.answer_task(kind).await
}

/// `GET /api/v1/admin/ai/providers`.
pub async fn list_providers(
    State(state): State<Arc<AppState>>,
    _caller: AdminCaller,
) -> ApiResult<Response> {
    Ok(Json(json!({"items": state.providers})).into_response())
}

/// `GET /api/v1/admin/audit/ai-media`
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
