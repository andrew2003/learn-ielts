//! The checks every request under `/api/v1` goes through, in this order: path hygiene, the
//! admin lock, the route, the app version, CSRF, the token, the rate limit, the staff role and
//! second factor on admin routes. Then the request is answered by the gateway itself or passed
//! on.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, Method};
use axum::response::Response;
use common::auth::{AccessClaims, Role};
use sha2::{Digest, Sha256};

use super::errors::{self, not_found};
use super::headers::{
    APP_VERSION_HEADER, REQUESTED_WITH_HEADER, REQUESTED_WITH_VALUE, STEP_UP_HEADER, access_token,
    bearer, has_app_cookie, text,
};
use super::observe::UserHash;
use super::{events, meta, proxy};
use crate::app::AppState;
use crate::auth::{AuthFailure, unix_ms};
use crate::domain::path::is_clean;
use crate::domain::rate::{Bucket, Decision};
use crate::domain::routes::{self, Target};
use crate::domain::version::{Version, is_rescue_path};

const USER_HASH_BYTES: usize = 8;

pub async fn handle(State(state): State<Arc<AppState>>, request: Request) -> Response {
    let mut user_hash = None;
    let mut response = run(&state, request, &mut user_hash).await;
    if let Some(hash) = user_hash {
        response.extensions_mut().insert(UserHash(hash));
    }
    response
}

async fn run(state: &Arc<AppState>, request: Request, user_hash: &mut Option<String>) -> Response {
    let path = request.uri().path().to_owned();
    let method = request.method().clone();
    if !is_clean(&path) || routes::below_api(&path).is_none() {
        return not_found();
    }
    if routes::is_admin(&path) && !state.auth.revocation_list_loaded() {
        return errors::admin_locked();
    }
    let target = routes::resolve(&path);
    let rest = routes::below_api(&path).unwrap_or_default();
    let upstream = match target {
        Target::NotFound => return not_found(),
        Target::Meta | Target::Events if method != Method::GET => {
            return errors::method_not_allowed().await;
        }
        Target::Service(upstream) => Some(upstream),
        Target::Meta | Target::Events => None,
    };
    if let Some(rejection) = check_version(state, request.headers(), method.as_str(), rest) {
        return rejection;
    }
    if let Some(rejection) = check_csrf(state, request.headers(), &method) {
        return rejection;
    }

    let public = routes::is_public(method.as_str(), &path);
    let mut claims = None;
    if !public {
        state.auth.wait_until_open().await;
        match authenticate(state, request.headers()).await {
            Ok(found) => {
                *user_hash = Some(hash_user(found.sub));
                claims = Some(found);
            }
            Err(failure) => return failure_response(failure),
        }
    }
    if target != Target::Events
        && let Some(rejection) = check_rate(state, &request, &method, &path, claims.as_ref())
    {
        return rejection;
    }

    let admin = routes::is_admin(&path);
    if admin && let Some(rejection) = check_staff(claims.as_ref()) {
        return rejection;
    }

    match (target, upstream) {
        (Target::Meta, _) => meta::answer(state),
        (Target::Events, _) => match claims {
            Some(claims) => events::open(state, request.headers(), &claims),
            None => errors::unauthenticated(),
        },
        (_, Some(upstream)) => {
            let confirmed = admin && confirmed(state, request.headers(), claims.as_ref());
            proxy::forward(state, upstream, request, claims.as_ref(), confirmed).await
        }
        _ => not_found(),
    }
}

fn check_version(
    state: &AppState,
    headers: &HeaderMap,
    method: &str,
    rest: &str,
) -> Option<Response> {
    let sent = text(headers, APP_VERSION_HEADER)?;
    if is_rescue_path(method, rest) {
        return None;
    }
    match Version::parse(sent) {
        Err(_) => Some(errors::app_version_invalid()),
        Ok(version) if version.is_older_than(state.config.min_app_version) => Some(
            errors::app_too_old(&state.config.min_app_version.to_string()),
        ),
        Ok(_) => None,
    }
}

/// Writes from a browser must carry a header a page of another site cannot add on its own, and,
/// when cookies ride along, an `Origin` we know. A native app that sends a Bearer token has no
/// cookie to abuse and is not checked.
fn check_csrf(state: &AppState, headers: &HeaderMap, method: &Method) -> Option<Response> {
    let writes = matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if !writes || bearer(headers).is_some() {
        return None;
    }
    if text(headers, REQUESTED_WITH_HEADER) != Some(REQUESTED_WITH_VALUE) {
        return Some(errors::csrf_rejected());
    }
    if has_app_cookie(headers) {
        let allowed =
            text(headers, "origin").is_some_and(|origin| state.config.origins.allows(origin));
        if !allowed {
            return Some(errors::csrf_rejected());
        }
    }
    None
}

async fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<AccessClaims, AuthFailure> {
    let token = access_token(headers).ok_or(AuthFailure::Unauthenticated)?;
    state.auth.verify(token).await
}

fn check_staff(claims: Option<&AccessClaims>) -> Option<Response> {
    let Some(claims) = claims else {
        return Some(errors::unauthenticated());
    };
    let staff = claims
        .roles
        .iter()
        .any(|role| matches!(role, Role::Moderator | Role::Admin));
    if !staff {
        return Some(errors::forbidden());
    }
    (!claims.mfa).then(errors::two_factor_required)
}

fn confirmed(state: &AppState, headers: &HeaderMap, claims: Option<&AccessClaims>) -> bool {
    text(headers, STEP_UP_HEADER)
        .zip(claims)
        .is_some_and(|(token, claims)| state.auth.confirms(token, claims))
}

fn failure_response(failure: AuthFailure) -> Response {
    match failure {
        AuthFailure::Unauthenticated => errors::unauthenticated(),
        AuthFailure::SessionRevoked => errors::session_revoked(),
        AuthFailure::Unavailable => errors::auth_unavailable(),
    }
}

fn hash_user(user: uuid::Uuid) -> String {
    let digest = Sha256::digest(user.to_string().as_bytes());
    digest
        .iter()
        .take(USER_HASH_BYTES)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn client_ip(state: &AppState, request: &Request) -> String {
    let from_header = state.config.client_ip_header.as_ref().and_then(|name| {
        let value = text(request.headers(), name.as_str())?;
        let first = value.split(',').next()?.trim();
        (!first.is_empty()).then(|| first.to_owned())
    });
    from_header
        .or_else(|| {
            request
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|info| info.0.ip().to_string())
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn check_rate(
    state: &AppState,
    request: &Request,
    method: &Method,
    path: &str,
    claims: Option<&AccessClaims>,
) -> Option<Response> {
    let (bucket, key) = match claims {
        Some(claims) => {
            let reads = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
            let bucket = if reads {
                Bucket::UserRead
            } else {
                Bucket::UserWrite
            };
            (bucket, claims.sub.to_string())
        }
        None => (anonymous_bucket(path), client_ip(state, request)),
    };
    let now = unix_ms(state.clock.as_ref());
    match state.limit(bucket, &key, now) {
        Decision::Allowed => None,
        Decision::Limited { retry_after_secs } => Some(errors::rate_limited(retry_after_secs)),
    }
}

fn anonymous_bucket(path: &str) -> Bucket {
    match routes::below_api(path) {
        Some("auth/otp") => Bucket::OtpRequest,
        Some("auth/otp/verify") => Bucket::OtpVerify,
        Some("auth/refresh") => Bucket::Refresh,
        _ => Bucket::AnonymousOther,
    }
}
