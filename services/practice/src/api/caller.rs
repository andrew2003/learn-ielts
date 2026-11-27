//! Who is calling. Only the signed `X-Internal-Auth` token answers that: the caller's ids never
//! come from a body, a query or any other header.

use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims};
use common::problem::Problem;
use uuid::Uuid;

use super::error::ApiError;
use crate::app::AppState;

fn verified(parts: &Parts, state: &AppState) -> Result<InternalClaims, ApiError> {
    let token = parts
        .headers
        .get(INTERNAL_AUTH_HEADER)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
    state
        .internal_key
        .verify(token, state.clock.now())
        .map_err(|_| ApiError::from(Problem::unauthenticated()))
}

/// A signed-in person, as the gateway vouches for them.
#[derive(Debug, Clone, Copy)]
pub struct UserCaller {
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub device_id: Uuid,
}

impl FromRequestParts<Arc<AppState>> for UserCaller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let claims = verified(parts, state)?;
        let (user_id, session_id, device_id) = claims
            .user()
            .ok_or_else(|| ApiError::from(Problem::unauthenticated()))?;
        Ok(Self {
            user_id,
            session_id,
            device_id,
        })
    }
}

/// Another service (or the gateway) speaking for itself, with no user in the token.
#[derive(Debug, Clone)]
pub struct ServiceCaller {
    pub service: String,
}

impl FromRequestParts<Arc<AppState>> for ServiceCaller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let claims = verified(parts, state)?;
        if !claims.is_service_only() {
            return Err(ApiError::from(Problem::unauthenticated()));
        }
        Ok(Self {
            service: claims.iss,
        })
    }
}
