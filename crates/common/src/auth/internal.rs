//! Internal token: sent by the gateway (or a service) in `X-Internal-Auth`, HS256, 60 seconds.
//! A token with `uid`, `sid` and `did` speaks for a signed-in user; one without them speaks
//! for the calling service only.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use super::access::{Role, VerifyError};

pub const INTERNAL_AUTH_HEADER: &str = "X-Internal-Auth";
pub const INTERNAL_TOKEN_TTL_SECS: i64 = 60;
const MIN_KEY_BYTES: usize = 32;
/// Fixed key for a development machine where everything listens on loopback only.
const DEVELOPMENT_KEY: &[u8] = b"learn-ielts-development-internal-auth-key!";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InternalClaims {
    /// The calling service, for example `gateway`.
    pub iss: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did: Option<Uuid>,
    #[serde(default)]
    pub roles: Vec<Role>,
    #[serde(default)]
    pub groups: Vec<String>,
    /// The person confirmed again a moment ago, so a dangerous action may run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub step_up: bool,
    pub trace_id: String,
    pub iat: i64,
    pub exp: i64,
}

impl InternalClaims {
    /// A token for a service call that is not made for a user.
    pub fn for_service(issuer: &str, trace_id: &str, now: OffsetDateTime) -> Self {
        let iat = now.unix_timestamp();
        Self {
            iss: issuer.to_owned(),
            uid: None,
            sid: None,
            did: None,
            roles: Vec::new(),
            groups: Vec::new(),
            step_up: false,
            trace_id: trace_id.to_owned(),
            iat,
            exp: iat + INTERNAL_TOKEN_TTL_SECS,
        }
    }

    #[must_use]
    pub fn with_user(
        mut self,
        user: Uuid,
        session: Uuid,
        device: Uuid,
        roles: Vec<Role>,
        groups: Vec<String>,
    ) -> Self {
        self.uid = Some(user);
        self.sid = Some(session);
        self.did = Some(device);
        self.roles = roles;
        self.groups = groups;
        self
    }

    #[must_use]
    pub fn with_step_up(mut self) -> Self {
        self.step_up = true;
        self
    }

    /// `(user, session, device)` when the token speaks for a user, and all three are present.
    pub fn user(&self) -> Option<(Uuid, Uuid, Uuid)> {
        Some((self.uid?, self.sid?, self.did?))
    }

    pub fn is_service_only(&self) -> bool {
        self.uid.is_none() && self.sid.is_none() && self.did.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InternalKeyError {
    #[error("INTERNAL_AUTH_KEY is not valid base64")]
    NotBase64,
    #[error("INTERNAL_AUTH_KEY must hold at least {MIN_KEY_BYTES} bytes")]
    TooShort,
}

#[derive(Clone)]
pub struct InternalKey {
    secret: Vec<u8>,
}

impl std::fmt::Debug for InternalKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InternalKey(<hidden>)")
    }
}

impl InternalKey {
    pub fn from_base64(text: &str) -> Result<Self, InternalKeyError> {
        let bytes = STANDARD
            .decode(text.trim())
            .map_err(|_| InternalKeyError::NotBase64)?;
        if bytes.len() < MIN_KEY_BYTES {
            return Err(InternalKeyError::TooShort);
        }
        Ok(Self { secret: bytes })
    }

    /// For machines where every service listens on loopback. Never used on another bind.
    pub fn development() -> Self {
        Self {
            secret: DEVELOPMENT_KEY.to_vec(),
        }
    }

    pub fn sign(&self, claims: &InternalClaims) -> Result<String, VerifyError> {
        let key = EncodingKey::from_secret(&self.secret).map_err(|_| VerifyError::Malformed)?;
        jsonwebtoken::encode(&Header::new(Algorithm::HS256), claims, &key)
            .map_err(|_| VerifyError::Malformed)
    }

    pub fn verify(&self, token: &str, now: OffsetDateTime) -> Result<InternalClaims, VerifyError> {
        let header = jsonwebtoken::decode_header(token).map_err(|_| VerifyError::Malformed)?;
        if header.alg != Algorithm::HS256 {
            return Err(VerifyError::BadSignature);
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.algorithms = vec![Algorithm::HS256];
        validation.validate_exp = false;
        validation.required_spec_claims.clear();
        let key = DecodingKey::from_secret(&self.secret).map_err(|_| VerifyError::Malformed)?;
        let data =
            jsonwebtoken::decode::<InternalClaims>(token, &key, &validation).map_err(|error| {
                match error.kind() {
                    jsonwebtoken::errors::ErrorKind::InvalidSignature
                    | jsonwebtoken::errors::ErrorKind::InvalidAlgorithm => {
                        VerifyError::BadSignature
                    }
                    _ => VerifyError::Malformed,
                }
            })?;
        if now.unix_timestamp() > data.claims.exp {
            return Err(VerifyError::Expired);
        }
        Ok(data.claims)
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    fn key(byte: u8) -> InternalKey {
        InternalKey::from_base64(&STANDARD.encode([byte; 32])).unwrap()
    }

    fn user_claims() -> InternalClaims {
        InternalClaims::for_service("gateway", "trace-1", now()).with_user(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            vec![Role::Learner],
            vec![],
        )
    }

    #[test]
    fn t1_15_internal_token_round_trip() {
        let key = key(1);
        let claims = user_claims();
        let token = key.sign(&claims).unwrap();
        assert_eq!(key.verify(&token, now()).unwrap(), claims);
        assert_eq!(claims.exp - claims.iat, INTERNAL_TOKEN_TTL_SECS);
    }

    #[test]
    fn f14_r07_step_up_is_off_unless_the_token_says_so() {
        let key = key(1);
        let plain = user_claims();
        let confirmed = user_claims().with_step_up();
        assert!(!plain.step_up);
        assert!(confirmed.step_up);
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("step_up"), "{text}");
        for claims in [plain, confirmed] {
            let token = key.sign(&claims).unwrap();
            assert_eq!(key.verify(&token, now()).unwrap(), claims);
        }
    }

    #[test]
    fn t1_15_internal_token_dies_after_sixty_seconds() {
        let key = key(1);
        let token = key.sign(&user_claims()).unwrap();
        assert!(key.verify(&token, now() + Duration::seconds(60)).is_ok());
        assert_eq!(
            key.verify(&token, now() + Duration::seconds(61)),
            Err(VerifyError::Expired)
        );
    }

    #[test]
    fn t1_15_internal_token_from_another_key_is_refused() {
        let token = key(1).sign(&user_claims()).unwrap();
        assert_eq!(key(2).verify(&token, now()), Err(VerifyError::BadSignature));
        assert!(InternalKey::development().verify(&token, now()).is_err());
    }

    #[test]
    fn t1_15_internal_token_user_and_service_are_told_apart() {
        let key = key(1);
        let user = key.sign(&user_claims()).unwrap();
        let service = key
            .sign(&InternalClaims::for_service("learning", "t", now()))
            .unwrap();
        let user = key.verify(&user, now()).unwrap();
        let service = key.verify(&service, now()).unwrap();
        assert_eq!(
            user.user(),
            Some((Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)))
        );
        assert!(!user.is_service_only());
        assert_eq!(service.user(), None);
        assert!(service.is_service_only());
        assert_eq!(service.iss, "learning");
    }

    #[test]
    fn t1_15_internal_token_refuses_other_algorithms_and_garbage() {
        let key = key(1);
        let claims = user_claims();
        let header = jsonwebtoken::encode(
            &Header::new(Algorithm::HS512),
            &claims,
            &EncodingKey::from_secret(&[1; 32]).unwrap(),
        )
        .unwrap();
        assert_eq!(key.verify(&header, now()), Err(VerifyError::BadSignature));
        for text in ["", "x", "a.b.c"] {
            assert!(key.verify(text, now()).is_err(), "{text}");
        }
    }

    #[test]
    fn short_or_invalid_keys_are_refused() {
        assert_eq!(
            InternalKey::from_base64("not base64!").unwrap_err(),
            InternalKeyError::NotBase64
        );
        assert_eq!(
            InternalKey::from_base64(&STANDARD.encode([1u8; 31])).unwrap_err(),
            InternalKeyError::TooShort
        );
    }
}
