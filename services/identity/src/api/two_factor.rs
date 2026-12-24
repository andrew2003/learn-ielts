//! `/api/v1/auth/2fa*` and `/api/v1/auth/step-up`: the second factor of staff.
//!
//! Every write here needs an `Idempotency-Key`, but nothing of it is remembered: the answers
//! carry the secret, the recovery codes and the step-up token.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use common::audit::{self, Actor, Code, Entry};
use common::auth::StepUpClaims;
use common::problem::{Problem, code};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::auth::{Standing, issue_access, standing_of};
use super::body::{FieldReader, parse_object, read_body};
use super::caller::StaffCaller;
use super::cookies;
use super::error::{ApiError, ApiResult};
use super::idempotent::{Reply, key_of};
use super::views;
use crate::app::AppState;
use crate::domain::totp;
use crate::domain::two_factor::{
    RECOVERY_CODE_BYTES, RECOVERY_CODE_COUNT, normalize_recovery_code, recovery_code,
};
use crate::keys::NONCE_BYTES;
use crate::store::{accounts, sessions, two_factor};

pub const TOTP_INVALID: &str = "TOTP_INVALID";
pub const ALREADY_ENABLED: &str = "ALREADY_ENABLED";
pub const TWO_FACTOR_REQUIRED: &str = "TWO_FACTOR_REQUIRED";
const MAX_RECOVERY_CODE_CHARS: usize = 40;

fn wrong_code() -> ApiError {
    ApiError::from(Problem::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        TOTP_INVALID,
        "The code is wrong.",
    ))
}

fn wait(seconds: u64) -> ApiError {
    ApiError::from(
        Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            code::RATE_LIMITED,
            "Too many wrong codes.",
        )
        .with_retry_after(seconds),
    )
}

fn failure(what: &str) -> ApiError {
    tracing::error!(what, "two-step sign-in cannot continue");
    ApiError::from(Problem::internal())
}

fn random<const N: usize>(state: &AppState) -> ApiResult<[u8; N]> {
    let mut bytes = [0u8; N];
    if state.random.fill(&mut bytes) {
        Ok(bytes)
    } else {
        Err(failure("no random bytes"))
    }
}

pub async fn status(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
) -> ApiResult<Response> {
    let mut connection = state.pool.acquire().await?;
    let enabled = two_factor::get(&mut connection, caller.user_id)
        .await?
        .is_some_and(|row| row.enabled_at.is_some());
    let verified = sessions::passed_two_factor(&mut connection, caller.user_id, caller.session_id)
        .await?
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"enabled": enabled, "verified": verified}),
    )
    .into_response())
}

pub async fn setup(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    headers: HeaderMap,
) -> ApiResult<Response> {
    key_of(&headers)?;
    let secret: [u8; totp::SECRET_BYTES] = random(&state)?;
    let nonce: [u8; NONCE_BYTES] = random(&state)?;
    let sealed = state
        .keys
        .seal_secret(caller.user_id, nonce, &secret)
        .map_err(|_| failure("the secret cannot be sealed"))?;
    let mut connection = state.pool.acquire().await?;
    let email = accounts::get(&mut connection, caller.user_id)
        .await?
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?
        .email;
    let saved = two_factor::save_pending(
        &mut connection,
        caller.user_id,
        &sealed,
        &nonce,
        state.clock.now(),
    )
    .await?;
    if !saved {
        return Err(ApiError::from(Problem::new(
            StatusCode::CONFLICT,
            ALREADY_ENABLED,
            "Two-step sign-in is already on.",
        )));
    }
    Ok(Reply::json(
        StatusCode::OK,
        json!({"otpauth_url": totp::otpauth_url(&email, &secret)}),
    )
    .into_response())
}

/// What the person shows: a code of the authenticator, or a recovery code.
#[derive(Clone, Copy)]
enum Proof<'a> {
    Code(&'a str),
    Recovery(&'a str),
}

fn read_code(bytes: &[u8]) -> ApiResult<String> {
    let map = parse_object(bytes, &["code"])?;
    let mut reader = FieldReader::new();
    let code = reader.string(&map, "code").map(str::to_owned);
    if code
        .as_deref()
        .is_some_and(|code| !totp::is_code_format(code))
    {
        reader.invalid("code");
    }
    reader.finish()?;
    code.ok_or_else(|| ApiError::from(Problem::internal()))
}

fn read_recovery_code(bytes: &[u8]) -> ApiResult<String> {
    let map = parse_object(bytes, &["recovery_code"])?;
    let mut reader = FieldReader::new();
    let code = reader.string(&map, "recovery_code").map(str::to_owned);
    if code
        .as_deref()
        .is_some_and(|code| code.chars().count() > MAX_RECOVERY_CODE_CHARS)
    {
        reader.invalid("recovery_code");
    }
    reader.finish()?;
    code.ok_or_else(|| ApiError::from(Problem::internal()))
}

/// Checks one proof while the person's row is locked. A wrong one is counted and kept; a right
/// one returns the open transaction, and whether it just turned two-step sign-in on.
async fn prove(
    state: &AppState,
    user_id: Uuid,
    proof: Proof<'_>,
    now: OffsetDateTime,
) -> ApiResult<(Transaction<'static, Postgres>, bool)> {
    let mut transaction = state.pool.begin().await?;
    let row = two_factor::lock(&mut transaction, user_id)
        .await?
        .filter(|row| row.enabled_at.is_some() || matches!(proof, Proof::Code(_)))
        .ok_or_else(wrong_code)?;
    if let Some(seconds) = row.failures().wait_secs(now) {
        return Err(wait(seconds));
    }
    let step = match proof {
        Proof::Code(code) => {
            let secret = state
                .keys
                .open_secret(user_id, &row.nonce, &row.secret_enc)
                .map_err(|_| failure("the stored secret cannot be read"))?;
            totp::matching_step(&secret, code, now, row.last_step)
        }
        Proof::Recovery(code) => {
            let hmac = state
                .keys
                .recovery_hmac(user_id, &normalize_recovery_code(code));
            two_factor::use_recovery_code(&mut transaction, user_id, &hmac, now)
                .await?
                .then_some(row.last_step)
        }
    };
    let Some(step) = step else {
        let failures = row.failures().after_wrong_code(now);
        two_factor::save_failures(&mut transaction, user_id, failures).await?;
        transaction.commit().await?;
        tracing::warn!(user_id = %user_id, "a wrong second-factor code");
        return Err(failures.wait_secs(now).map_or_else(wrong_code, wait));
    };
    two_factor::save_use(&mut transaction, user_id, step, now).await?;
    Ok((transaction, row.enabled_at.is_none()))
}

async fn record(
    state: &AppState,
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    standing: &Standing,
    action: &'static str,
    now: OffsetDateTime,
) -> ApiResult<()> {
    let role = standing
        .roles
        .iter()
        .copied()
        .max()
        .ok_or_else(|| failure("a staff account without a role"))?;
    let entry = Entry {
        actor: Actor::Person { id: user_id, role },
        action,
        target_type: "user",
        target_id: Code::from(user_id),
        before: Vec::new(),
        after: Vec::new(),
        reason: None,
    };
    audit::record(transaction, state.ids.next_id(), now, &entry).await?;
    Ok(())
}

/// Marks the session and makes the access cookie that says so.
async fn pass_session(
    state: &AppState,
    transaction: &mut Transaction<'_, Postgres>,
    caller: StaffCaller,
    now: OffsetDateTime,
) -> ApiResult<(Standing, String)> {
    if !sessions::mark_two_factor(transaction, caller.user_id, caller.session_id, now).await? {
        return Err(ApiError::from(Problem::unauthenticated()));
    }
    let standing = standing_of(transaction, caller.user_id, true, now).await?;
    let (access, _) = issue_access(
        state,
        caller.user_id,
        caller.session_id,
        caller.device_id,
        &standing,
        now,
    )?;
    Ok((standing, cookies::access(&access)))
}

pub async fn verify(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    key_of(&headers)?;
    let code = read_code(&read_body(body).await?)?;
    let now = state.clock.now();
    let (mut transaction, first_time) =
        prove(&state, caller.user_id, Proof::Code(&code), now).await?;
    let (standing, cookie) = pass_session(&state, &mut transaction, caller, now).await?;
    let mut recovery_codes = Vec::new();
    if first_time {
        for _ in 0..RECOVERY_CODE_COUNT {
            recovery_codes.push(recovery_code(random::<RECOVERY_CODE_BYTES>(&state)?));
        }
        let hmacs: Vec<Vec<u8>> = recovery_codes
            .iter()
            .map(|code| {
                state
                    .keys
                    .recovery_hmac(caller.user_id, &normalize_recovery_code(code))
            })
            .collect();
        two_factor::replace_recovery_codes(&mut transaction, caller.user_id, &hmacs).await?;
        record(
            &state,
            &mut transaction,
            caller.user_id,
            &standing,
            "user.2fa_enabled",
            now,
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(
        Reply::json(StatusCode::OK, json!({"recovery_codes": recovery_codes}))
            .with_header(header::SET_COOKIE, &cookie)
            .into_response(),
    )
}

pub async fn recover(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    key_of(&headers)?;
    let code = read_recovery_code(&read_body(body).await?)?;
    let now = state.clock.now();
    let (mut transaction, _) = prove(&state, caller.user_id, Proof::Recovery(&code), now).await?;
    let (standing, cookie) = pass_session(&state, &mut transaction, caller, now).await?;
    record(
        &state,
        &mut transaction,
        caller.user_id,
        &standing,
        "user.2fa_recovery_used",
        now,
    )
    .await?;
    transaction.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT)
        .with_header(header::SET_COOKIE, &cookie)
        .into_response())
}

pub async fn step_up(
    State(state): State<Arc<AppState>>,
    caller: StaffCaller,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    key_of(&headers)?;
    let code = read_code(&read_body(body).await?)?;
    let now = state.clock.now();
    let passed = {
        let mut connection = state.pool.acquire().await?;
        sessions::passed_two_factor(&mut connection, caller.user_id, caller.session_id).await?
    };
    match passed {
        None => return Err(ApiError::from(Problem::unauthenticated())),
        Some(false) => {
            return Err(ApiError::from(Problem::new(
                StatusCode::FORBIDDEN,
                TWO_FACTOR_REQUIRED,
                "Pass two-step sign-in first.",
            )));
        }
        Some(true) => {}
    }
    let (transaction, _) = prove(&state, caller.user_id, Proof::Code(&code), now).await?;
    transaction.commit().await?;
    let claims = StepUpClaims::issue(now, caller.user_id, caller.session_id);
    let token = state
        .keys
        .signer()
        .sign_step_up(&claims)
        .map_err(|_| failure("the step-up token cannot be signed"))?;
    let expires_at = OffsetDateTime::from_unix_timestamp(claims.exp)
        .map_err(|_| failure("the expiry is out of range"))?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"step_up_token": token, "expires_at": views::rfc3339(expires_at)}),
    )
    .into_response())
}
