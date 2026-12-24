//! Tokens: the access token the gateway verifies and the short internal token between services.

pub mod access;
pub mod internal;

pub use access::{
    ACCESS_TOKEN_TTL_SECS, AccessClaims, AccessTokenSigner, AccessTokenVerifier, ISSUER, Jwk, Jwks,
    Role, STEP_UP_TTL_SECS, StepUpClaims, VerifyError,
};
pub use internal::{
    INTERNAL_AUTH_HEADER, INTERNAL_TOKEN_TTL_SECS, InternalClaims, InternalKey, InternalKeyError,
};
