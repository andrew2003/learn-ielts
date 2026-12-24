//! `/api/v1/auth/*`: ask for a code, exchange it for a session, refresh, sign out.

use std::sync::Arc;

use axum::Extension;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use common::auth::{AccessClaims, Role};
use common::problem::{Problem, code};
use common::trace::TraceId;
use serde_json::json;
use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::cookies;
use super::error::{ApiError, ApiResult};
use super::idempotent::{self, Call, Reply};
use super::views;
use crate::app::AppState;
use crate::domain::otp::{
    CODE_TTL_SECS, RESEND_AFTER_SECS, TryOutcome, generate_code, is_code_format, wrong_try,
};
use crate::domain::profile::{AccountType, DeviceInfo, Locale, device_info};
use crate::domain::session::{
    RefreshDecision, SessionFacts, decide_refresh, hash_refresh_token, new_refresh_token,
    session_expiry,
};
use crate::domain::{email, session};
use crate::events;
use crate::mail::CodeMail;
use crate::store::accounts::{self, UserRecord};
use crate::store::groups;
use crate::store::otp::{self, Claim, CreateOutcome, NewChallenge};
use crate::store::sessions::{self, NewSession, RevokeReason, Rotation};

const DEVICE_KEYS: [&str; 3] = ["name", "platform", "app_version"];

fn invalid_code() -> ApiError {
    ApiError::from(Problem::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        code::OTP_INVALID,
        "The code is wrong.",
    ))
}

fn rate_limited(retry_after_secs: u64) -> ApiError {
    ApiError::from(
        Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            code::OTP_RATE_LIMITED,
            "Too many codes asked.",
        )
        .with_retry_after(retry_after_secs),
    )
}

fn locked() -> ApiError {
    ApiError::from(
        Problem::new(
            StatusCode::TOO_MANY_REQUESTS,
            code::OTP_LOCKED,
            "Too many wrong codes; the challenge is locked.",
        )
        .with_retry_after(u64::try_from(RESEND_AFTER_SECS).unwrap_or(60)),
    )
}

fn random_failure() -> ApiError {
    tracing::error!("no random bytes are available");
    ApiError::from(Problem::internal())
}

// ---------------------------------------------------------------- request a code

pub async fn request_otp(
    State(state): State<Arc<AppState>>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let call = Call {
        scope: Uuid::nil(),
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || send_code(&state, &bytes)).await
}

async fn send_code(state: &AppState, bytes: &[u8]) -> ApiResult<Reply> {
    let map = parse_object(bytes, &["email", "locale", "account"])?;
    let mut reader = FieldReader::new();
    let email = reader.string(&map, "email").and_then(|raw| {
        let normalized = email::normalize(raw).ok();
        if normalized.is_none() {
            reader.invalid("email");
        }
        normalized
    });
    let locale = reader.string(&map, "locale").and_then(|raw| {
        let parsed = Locale::parse(raw);
        if parsed.is_none() {
            reader.invalid("locale");
        }
        parsed
    });
    let account = match map.get("account") {
        None => Some(AccountType::Learner),
        Some(value) => {
            let parsed = value.as_str().and_then(AccountType::parse);
            if parsed.is_none() {
                reader.invalid("account");
            }
            parsed
        }
    };
    reader.finish()?;
    let (Some(email), Some(locale), Some(account)) = (email, locale, account) else {
        return Err(ApiError::from(Problem::internal()));
    };

    let now = state.clock.now();
    let challenge_id = state.ids.next_id();
    let code = generate_code(state.random.as_ref()).ok_or_else(random_failure)?;
    let code_hmac = state.keys.code_hmac(challenge_id, &email, &code);
    let challenge = NewChallenge {
        id: challenge_id,
        email: &email,
        locale: locale.as_str(),
        account_type: account.as_str(),
        code_hmac: &code_hmac,
        now,
        expires_at: now + Duration::seconds(CODE_TTL_SECS),
    };
    match otp::create_challenge(&state.pool, &challenge).await? {
        CreateOutcome::RateLimited { retry_after_secs } => {
            return Err(rate_limited(retry_after_secs));
        }
        CreateOutcome::Created => {}
    }
    let mail = CodeMail {
        to: &email,
        locale,
        code: &code,
    };
    if state.mailer.send_code(mail).await.is_err() {
        otp::cancel_after_mail_failure(&state.pool, challenge_id, now).await?;
        tracing::warn!(challenge_id = %challenge_id, "sign-in code could not be mailed");
        return Err(ApiError::from(Problem::new(
            StatusCode::SERVICE_UNAVAILABLE,
            code::MAIL_UNAVAILABLE,
            "The code could not be sent. Try again later.",
        )));
    }
    tracing::info!(challenge_id = %challenge_id, "sign-in code sent");
    Ok(Reply::json(
        StatusCode::ACCEPTED,
        json!({
            "challenge_id": challenge_id,
            "expires_in": CODE_TTL_SECS,
            "resend_after": RESEND_AFTER_SECS,
        }),
    ))
}

// ---------------------------------------------------------------- verify the code

pub async fn verify_otp(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let call = Call {
        scope: Uuid::nil(),
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || sign_in(&state, &trace.0, &bytes)).await
}

struct VerifyInput {
    challenge_id: Uuid,
    code: String,
    device: DeviceInfo,
}

fn read_verify_input(bytes: &[u8]) -> ApiResult<VerifyInput> {
    let map = parse_object(bytes, &["challenge_id", "code", "device"])?;
    let mut reader = FieldReader::new();
    let challenge_id = reader.string(&map, "challenge_id").and_then(|raw| {
        let parsed = Uuid::parse_str(raw).ok();
        if parsed.is_none() {
            reader.invalid("challenge_id");
        }
        parsed
    });
    let code = reader.string(&map, "code").and_then(|raw| {
        if is_code_format(raw) {
            Some(raw.to_owned())
        } else {
            reader.invalid("code");
            None
        }
    });
    let device = reader
        .object(&map, "device", &DEVICE_KEYS)
        .and_then(|inner| {
            let name = reader.string(inner, "name");
            let platform = reader.string(inner, "platform");
            let app_version = reader.string(inner, "app_version");
            match (name, platform, app_version) {
                (Some(name), Some(platform), Some(app_version)) => {
                    match device_info(name, platform, app_version) {
                        Ok(info) => Some(info),
                        Err(errors) => {
                            reader.extend(errors);
                            None
                        }
                    }
                }
                _ => None,
            }
        });
    reader.finish()?;
    match (challenge_id, code, device) {
        (Some(challenge_id), Some(code), Some(device)) => Ok(VerifyInput {
            challenge_id,
            code,
            device,
        }),
        _ => Err(ApiError::from(Problem::internal())),
    }
}

async fn sign_in(state: &AppState, trace_id: &str, bytes: &[u8]) -> ApiResult<Reply> {
    let input = read_verify_input(bytes)?;
    let now = state.clock.now();
    let claimed = match otp::claim_try(&state.pool, input.challenge_id, now).await? {
        Claim::Counted(claimed) => claimed,
        Claim::Unknown | Claim::AlreadyUsed => return Err(invalid_code()),
        Claim::Locked => return Err(locked()),
        Claim::Expired => {
            return Err(ApiError::from(Problem::new(
                StatusCode::GONE,
                code::OTP_EXPIRED,
                "The code has expired.",
            )));
        }
    };
    if !state.keys.code_matches(
        &claimed.code_hmac,
        input.challenge_id,
        &claimed.email,
        &input.code,
    ) {
        return match wrong_try(claimed.attempts) {
            TryOutcome::Locked => {
                otp::cancel(&state.pool, input.challenge_id, now).await?;
                Err(locked())
            }
            TryOutcome::Wrong => Err(invalid_code()),
        };
    }

    let refresh_token = new_refresh_token(state.random.as_ref()).ok_or_else(random_failure)?;
    let refresh_hash = hash_refresh_token(&refresh_token);
    let mut transaction = state.pool.begin().await?;
    if !otp::consume(&mut transaction, input.challenge_id, now).await? {
        return Err(invalid_code());
    }
    let (found, created) = match AccountType::parse(&claimed.account_type) {
        Some(AccountType::Learner) => {
            accounts::find_or_create_learner(
                &mut transaction,
                state.ids.next_id(),
                &claimed.email,
                &claimed.locale,
                now,
            )
            .await?
        }
        Some(AccountType::Staff) => {
            let staff = accounts::find_staff(&mut transaction, &claimed.email).await?;
            (staff.ok_or_else(invalid_code)?, false)
        }
        None => return Err(ApiError::from(Problem::internal())),
    };
    // Read again under a row lock, held until the session is written: an administrator who locks
    // the account or changes its roles meanwhile waits, and then finds the session to end.
    let user = accounts::get_for_update(&mut transaction, found.id)
        .await?
        .filter(UserRecord::is_active)
        .ok_or_else(invalid_code)?;
    if created {
        events::user_created(
            &state.outbox,
            &mut transaction,
            user.id,
            &user.locale,
            &user.tz,
            trace_id,
        )
        .await?;
    }
    let session_id = state.ids.next_id();
    let device_id = state.ids.next_id();
    sessions::create(
        &mut transaction,
        &NewSession {
            session_id,
            device_id,
            user_id: user.id,
            device: &input.device,
            token_hash: &refresh_hash,
            now,
            expires_at: session_expiry(now, now),
        },
    )
    .await?;
    let standing = standing_of(&mut transaction, user.id, false, now).await?;
    transaction.commit().await?;
    tracing::info!(user_id = %user.id, session_id = %session_id, new_account = created, "signed in");

    let (access, claims) = issue_access(state, user.id, session_id, device_id, &standing, now)?;
    let body = views::session(
        session_id,
        device_id,
        expiry_of(&claims),
        views::me(&user, &standing.roles, &standing.groups),
    );
    Ok(Reply::json(StatusCode::OK, body)
        .with_header(header::SET_COOKIE, &cookies::access(&access))
        .with_header(header::SET_COOKIE, &cookies::refresh(&refresh_token)))
}

/// What an access token says about a person besides who they are.
pub(super) struct Standing {
    pub roles: Vec<Role>,
    /// Names of the groups that count now.
    pub groups: Vec<String>,
    /// The session passed the second factor.
    pub two_factor: bool,
}

pub(super) async fn standing_of(
    connection: &mut PgConnection,
    user_id: Uuid,
    two_factor: bool,
    now: OffsetDateTime,
) -> ApiResult<Standing> {
    Ok(Standing {
        roles: accounts::roles_of(connection, user_id).await?,
        groups: groups::active_names(connection, user_id, now).await?,
        two_factor,
    })
}

pub(super) fn issue_access(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    device_id: Uuid,
    standing: &Standing,
    now: OffsetDateTime,
) -> ApiResult<(String, AccessClaims)> {
    let mut claims = AccessClaims::issue(
        now,
        user_id,
        session_id,
        device_id,
        standing.roles.clone(),
        standing.groups.clone(),
        state.ids.next_id(),
    );
    claims.mfa = standing.two_factor;
    let token = state.keys.signer().sign(&claims).map_err(|error| {
        tracing::error!(error = %error, "cannot sign the access token");
        ApiError::from(Problem::internal())
    })?;
    Ok((token, claims))
}

fn expiry_of(claims: &AccessClaims) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(claims.exp).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

// ---------------------------------------------------------------- refresh

/// A `401` of the refresh route also clears both cookies, so a client that is out cannot loop.
/// Any other failure (a database error, say) leaves the cookies alone.
fn refresh_error_response(error: ApiError) -> Response {
    let clear = error.0.status == StatusCode::UNAUTHORIZED.as_u16();
    let mut response = error.into_response();
    if clear {
        cookies::append(response.headers_mut(), &cookies::clear_access());
        cookies::append(response.headers_mut(), &cookies::clear_refresh());
    }
    response
}

fn unauthorized(code_name: &str, title: &str) -> ApiError {
    ApiError::from(Problem::new(StatusCode::UNAUTHORIZED, code_name, title))
}

pub async fn refresh(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
) -> Response {
    match refresh_session(&state, &trace.0, &headers).await {
        Ok(response) => response,
        Err(error) => refresh_error_response(error),
    }
}

async fn refresh_session(
    state: &AppState,
    trace_id: &str,
    request_headers: &HeaderMap,
) -> ApiResult<Response> {
    let Some(presented) = cookies::read(request_headers, cookies::REFRESH_COOKIE) else {
        return Err(ApiError::from(Problem::unauthenticated()));
    };
    let presented_hash = hash_refresh_token(&presented);
    let now = state.clock.now();

    let mut transaction = state.pool.begin().await?;
    let Some(session_id) = sessions::session_of_token(&mut transaction, &presented_hash).await?
    else {
        return Err(ApiError::from(Problem::unauthenticated()));
    };
    let Some(row) = sessions::lock(&mut transaction, session_id).await? else {
        return Err(ApiError::from(Problem::unauthenticated()));
    };
    let facts = SessionFacts {
        revoked: row.revoked_at.is_some(),
        expires_at: row.expires_at,
        current_hash: &row.current_token_hash,
        previous_hash: row.previous_token_hash.as_deref(),
        rotated_at: row.rotated_at,
    };
    let decision = decide_refresh(&facts, &presented_hash, now);
    match decision {
        RefreshDecision::Revoked => {
            return Err(unauthorized(
                code::SESSION_REVOKED,
                "The session was signed out.",
            ));
        }
        RefreshDecision::Expired => {
            return Err(unauthorized(
                code::SESSION_EXPIRED,
                "The session has expired.",
            ));
        }
        RefreshDecision::Reused => {
            sessions::revoke_for_reuse(&mut transaction, row.id, now).await?;
            events::session_revoked(
                &state.outbox,
                &mut transaction,
                row.user_id,
                row.id,
                row.device_id,
                trace_id,
            )
            .await?;
            transaction.commit().await?;
            tracing::warn!(session_id = %row.id, "a refresh value was used again; session revoked");
            return Err(unauthorized(
                code::REFRESH_REUSED,
                "The refresh value was used before; the session is revoked.",
            ));
        }
        RefreshDecision::Rotate | RefreshDecision::Grace => {}
    }

    let user = accounts::get(&mut transaction, row.user_id)
        .await?
        .filter(UserRecord::is_active)
        .ok_or_else(|| unauthorized(code::SESSION_REVOKED, "The session was signed out."))?;
    let two_factor = row.two_factor_at.is_some();
    let standing = standing_of(&mut transaction, user.id, two_factor, now).await?;

    let mut new_refresh = None;
    if decision == RefreshDecision::Rotate {
        let token = new_refresh_token(state.random.as_ref()).ok_or_else(random_failure)?;
        let hash = hash_refresh_token(&token);
        sessions::rotate(
            &mut transaction,
            &Rotation {
                session: &row,
                new_hash: &hash,
                now,
                expires_at: session::session_expiry(now, row.created_at),
            },
        )
        .await?;
        new_refresh = Some(token);
    }
    transaction.commit().await?;

    let (access, claims) = issue_access(state, user.id, row.id, row.device_id, &standing, now)?;
    let body = views::session(
        row.id,
        row.device_id,
        expiry_of(&claims),
        views::me(&user, &standing.roles, &standing.groups),
    );
    let mut reply = Reply::json(StatusCode::OK, body)
        .with_header(header::SET_COOKIE, &cookies::access(&access));
    if let Some(token) = new_refresh {
        reply = reply.with_header(header::SET_COOKIE, &cookies::refresh(&token));
    }
    Ok(reply.into_response())
}

// ---------------------------------------------------------------- logout

pub async fn logout(
    State(state): State<Arc<AppState>>,
    Extension(trace): Extension<TraceId>,
    caller: UserCaller,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let call = Call {
        scope: caller.user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || sign_out(&state, &trace.0, caller)).await
}

async fn sign_out(state: &AppState, trace_id: &str, caller: UserCaller) -> ApiResult<Reply> {
    let now = state.clock.now();
    let mut transaction = state.pool.begin().await?;
    let ended = sessions::revoke_own(
        &mut transaction,
        caller.user_id,
        caller.session_id,
        RevokeReason::Logout,
        now,
    )
    .await?;
    if let Some(device_id) = ended {
        events::session_revoked(
            &state.outbox,
            &mut transaction,
            caller.user_id,
            caller.session_id,
            device_id,
            trace_id,
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(Reply::empty(StatusCode::NO_CONTENT)
        .with_header(header::SET_COOKIE, &cookies::clear_access())
        .with_header(header::SET_COOKIE, &cookies::clear_refresh()))
}
