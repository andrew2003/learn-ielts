//! Access token: a JWS compact token signed with EdDSA (Ed25519). The service that signs it
//! publishes the public key as a JWK set; every other service only verifies.

use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::SigningKey;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

pub const ISSUER: &str = "learn-ielts-identity";
/// Lifetime of an access token.
pub const ACCESS_TOKEN_TTL_SECS: i64 = 600;
/// Lifetime of a step-up token: how long "confirmed a moment ago" lasts.
pub const STEP_UP_TTL_SECS: i64 = 300;
/// Header `typ` of a step-up token; it keeps the two tokens apart although one key signs both.
const STEP_UP_TYPE: &str = "stepup+jwt";
const STEP_UP_PURPOSE: &str = "step_up";
/// Clock difference between services that is still accepted.
const LEEWAY_SECS: i64 = 5;
const KEY_ID_HEX_LEN: usize = 16;
/// Fixed ASN.1 prefix of an Ed25519 private key in PKCS#8; the 32-byte seed follows.
const PKCS8_ED25519_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];
const KEY_TYPE: &str = "OKP";
const CURVE: &str = "Ed25519";
const KEY_USE: &str = "sig";
const ALGORITHM_NAME: &str = "EdDSA";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Learner,
    Moderator,
    Admin,
}

impl Role {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Learner => "learner",
            Self::Moderator => "moderator",
            Self::Admin => "admin",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "learner" => Some(Self::Learner),
            "moderator" => Some(Self::Moderator),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessClaims {
    pub iss: String,
    pub sub: Uuid,
    pub sid: Uuid,
    pub did: Uuid,
    pub roles: Vec<Role>,
    pub groups: Vec<String>,
    /// The session passed the second sign-in factor.
    #[serde(default)]
    pub mfa: bool,
    pub iat: i64,
    pub exp: i64,
    pub jti: Uuid,
}

impl AccessClaims {
    /// Claims issued at `now`, valid for [`ACCESS_TOKEN_TTL_SECS`].
    pub fn issue(
        now: OffsetDateTime,
        user: Uuid,
        session: Uuid,
        device: Uuid,
        roles: Vec<Role>,
        groups: Vec<String>,
        token_id: Uuid,
    ) -> Self {
        let iat = now.unix_timestamp();
        Self {
            iss: ISSUER.to_owned(),
            sub: user,
            sid: session,
            did: device,
            roles,
            groups,
            mfa: false,
            iat,
            exp: iat + ACCESS_TOKEN_TTL_SECS,
            jti: token_id,
        }
    }
}

/// Proof that the person of one session confirmed with the second factor just now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepUpClaims {
    pub purpose: String,
    pub sub: Uuid,
    pub sid: Uuid,
    pub iat: i64,
    pub exp: i64,
}

impl StepUpClaims {
    /// Claims issued at `now`, valid for [`STEP_UP_TTL_SECS`].
    pub fn issue(now: OffsetDateTime, user: Uuid, session: Uuid) -> Self {
        let iat = now.unix_timestamp();
        Self {
            purpose: STEP_UP_PURPOSE.to_owned(),
            sub: user,
            sid: session,
            iat,
            exp: iat + STEP_UP_TTL_SECS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    #[error("token has expired")]
    Expired,
    #[error("token signature or algorithm is not accepted")]
    BadSignature,
    #[error("token is signed with a key that is not known")]
    UnknownKey,
    #[error("token is malformed")]
    Malformed,
}

#[derive(Debug, thiserror::Error)]
#[error("cannot sign the token: {0}")]
pub struct SignError(jsonwebtoken::errors::Error);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwk {
    pub kty: String,
    pub crv: String,
    pub kid: String,
    #[serde(rename = "use")]
    pub key_use: String,
    pub alg: String,
    pub x: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwks {
    pub keys: Vec<Jwk>,
}

pub struct AccessTokenSigner {
    encoding: EncodingKey,
    kid: String,
    x: String,
}

impl std::fmt::Debug for AccessTokenSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessTokenSigner")
            .field("kid", &self.kid)
            .finish_non_exhaustive()
    }
}

impl AccessTokenSigner {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let public = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let digest = Sha256::digest(public);
        let mut kid = String::with_capacity(KEY_ID_HEX_LEN);
        for byte in digest.iter().take(KEY_ID_HEX_LEN / 2) {
            kid.push_str(&format!("{byte:02x}"));
        }
        let mut der = Vec::with_capacity(PKCS8_ED25519_PREFIX.len() + seed.len());
        der.extend_from_slice(&PKCS8_ED25519_PREFIX);
        der.extend_from_slice(&seed);
        Self {
            encoding: EncodingKey::from_ed_der(&der),
            kid,
            x: URL_SAFE_NO_PAD.encode(public),
        }
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }

    pub fn sign(&self, claims: &AccessClaims) -> Result<String, SignError> {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some(self.kid.clone());
        jsonwebtoken::encode(&header, claims, &self.encoding).map_err(SignError)
    }

    pub fn sign_step_up(&self, claims: &StepUpClaims) -> Result<String, SignError> {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some(self.kid.clone());
        header.typ = Some(STEP_UP_TYPE.to_owned());
        jsonwebtoken::encode(&header, claims, &self.encoding).map_err(SignError)
    }

    pub fn jwks(&self) -> Jwks {
        Jwks {
            keys: vec![Jwk {
                kty: KEY_TYPE.to_owned(),
                crv: CURVE.to_owned(),
                kid: self.kid.clone(),
                key_use: KEY_USE.to_owned(),
                alg: ALGORITHM_NAME.to_owned(),
                x: self.x.clone(),
            }],
        }
    }
}

pub struct AccessTokenVerifier {
    keys: HashMap<String, DecodingKey>,
}

impl AccessTokenVerifier {
    /// Keys that are not Ed25519 signing keys are ignored: they could never verify a token.
    pub fn from_jwks(jwks: &Jwks) -> Self {
        let keys = jwks
            .keys
            .iter()
            .filter(|key| key.kty == KEY_TYPE && key.crv == CURVE && key.alg == ALGORITHM_NAME)
            .filter_map(|key| {
                DecodingKey::from_ed_components(&key.x)
                    .ok()
                    .map(|decoding| (key.kid.clone(), decoding))
            })
            .collect();
        Self { keys }
    }

    /// The signed claims of a token whose header `typ` passes `accepts`. The algorithm is pinned
    /// to EdDSA: a token that says `none` or `HS256` is never accepted.
    fn signed<T: serde::de::DeserializeOwned>(
        &self,
        token: &str,
        accepts: impl Fn(Option<&str>) -> bool,
    ) -> Result<T, VerifyError> {
        let header = jsonwebtoken::decode_header(token).map_err(|_| VerifyError::Malformed)?;
        if header.alg != Algorithm::EdDSA {
            return Err(VerifyError::BadSignature);
        }
        if !accepts(header.typ.as_deref()) {
            return Err(VerifyError::Malformed);
        }
        let kid = header.kid.ok_or(VerifyError::Malformed)?;
        let key = self.keys.get(&kid).ok_or(VerifyError::UnknownKey)?;
        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.algorithms = vec![Algorithm::EdDSA];
        validation.validate_exp = false;
        validation.required_spec_claims.clear();
        let data =
            jsonwebtoken::decode::<T>(token, key, &validation).map_err(|error| {
                match error.kind() {
                    jsonwebtoken::errors::ErrorKind::InvalidSignature
                    | jsonwebtoken::errors::ErrorKind::InvalidAlgorithm
                    | jsonwebtoken::errors::ErrorKind::InvalidKeyFormat => {
                        VerifyError::BadSignature
                    }
                    _ => VerifyError::Malformed,
                }
            })?;
        Ok(data.claims)
    }

    pub fn verify(&self, token: &str, now: OffsetDateTime) -> Result<AccessClaims, VerifyError> {
        let claims: AccessClaims = self.signed(token, |typ| typ != Some(STEP_UP_TYPE))?;
        if claims.iss != ISSUER {
            return Err(VerifyError::BadSignature);
        }
        if now.unix_timestamp() > claims.exp + LEEWAY_SECS {
            return Err(VerifyError::Expired);
        }
        Ok(claims)
    }

    pub fn verify_step_up(
        &self,
        token: &str,
        now: OffsetDateTime,
    ) -> Result<StepUpClaims, VerifyError> {
        let claims: StepUpClaims = self.signed(token, |typ| typ == Some(STEP_UP_TYPE))?;
        if claims.purpose != STEP_UP_PURPOSE {
            return Err(VerifyError::Malformed);
        }
        if now.unix_timestamp() > claims.exp + LEEWAY_SECS {
            return Err(VerifyError::Expired);
        }
        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    fn claims(at: OffsetDateTime) -> AccessClaims {
        AccessClaims::issue(
            at,
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            vec![Role::Learner],
            vec![],
            Uuid::from_u128(4),
        )
    }

    fn signer(seed_byte: u8) -> AccessTokenSigner {
        AccessTokenSigner::from_seed([seed_byte; 32])
    }

    fn forge(header: &str, claims: &AccessClaims, signature: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(header);
        let body = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
        format!("{header}.{body}.{signature}")
    }

    #[test]
    fn t1_15_access_token_round_trip() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let expected = claims(now());
        let token = signer.sign(&expected).unwrap();
        assert_eq!(verifier.verify(&token, now()).unwrap(), expected);
        assert_eq!(expected.exp - expected.iat, ACCESS_TOKEN_TTL_SECS);
        assert_eq!(expected.iss, ISSUER);
    }

    #[test]
    fn t1_15_access_token_expires_with_a_small_leeway() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let token = signer.sign(&claims(now())).unwrap();
        let at_expiry = now() + Duration::seconds(ACCESS_TOKEN_TTL_SECS);
        assert!(verifier.verify(&token, at_expiry).is_ok());
        assert!(
            verifier
                .verify(&token, at_expiry + Duration::seconds(LEEWAY_SECS))
                .is_ok()
        );
        assert_eq!(
            verifier.verify(&token, at_expiry + Duration::seconds(LEEWAY_SECS + 1)),
            Err(VerifyError::Expired)
        );
    }

    #[test]
    fn t1_15_access_token_from_another_key_is_refused() {
        let signer = signer(7);
        let other = self::signer(8);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let token = other.sign(&claims(now())).unwrap();
        assert_eq!(verifier.verify(&token, now()), Err(VerifyError::UnknownKey));
    }

    #[test]
    fn t1_15_access_token_with_a_swapped_signature_is_refused() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let good = signer.sign(&claims(now())).unwrap();
        let mut other_claims = claims(now());
        other_claims.roles = vec![Role::Admin];
        let evil = signer.sign(&other_claims).unwrap();
        let (head_and_body, _) = good.rsplit_once('.').unwrap();
        let (_, evil_signature) = evil.rsplit_once('.').unwrap();
        let forged = format!("{head_and_body}.{evil_signature}");
        assert_eq!(
            verifier.verify(&forged, now()),
            Err(VerifyError::BadSignature)
        );
    }

    #[test]
    fn t1_15_access_token_with_none_or_hs256_is_refused() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let claims = claims(now());
        let kid = signer.kid();
        for alg in ["none", "HS256", "HS512", "RS256"] {
            let header = format!(r#"{{"alg":"{alg}","typ":"JWT","kid":"{kid}"}}"#);
            let token = forge(&header, &claims, "c2ln");
            assert!(verifier.verify(&token, now()).is_err(), "{alg}");
        }
        let unsigned = forge(&format!(r#"{{"alg":"none","kid":"{kid}"}}"#), &claims, "");
        assert!(verifier.verify(&unsigned, now()).is_err());
    }

    #[test]
    fn t1_15_access_token_garbage_is_malformed() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        for text in ["", "abc", "a.b.c", "a.b"] {
            assert_eq!(
                verifier.verify(text, now()),
                Err(VerifyError::Malformed),
                "{text}"
            );
        }
    }

    #[test]
    fn t1_15_jwks_publishes_the_public_key() {
        let signer = signer(7);
        let jwks = signer.jwks();
        assert_eq!(jwks.keys.len(), 1);
        let key = &jwks.keys[0];
        assert_eq!(key.kty, "OKP");
        assert_eq!(key.crv, "Ed25519");
        assert_eq!(key.alg, "EdDSA");
        assert_eq!(key.key_use, "sig");
        assert_eq!(key.kid.len(), KEY_ID_HEX_LEN);
        assert_eq!(key.kid, signer.kid());
        assert_eq!(URL_SAFE_NO_PAD.decode(&key.x).unwrap().len(), 32);
        let json = serde_json::to_value(&jwks).unwrap();
        assert_eq!(json["keys"][0]["use"], "sig");
        assert!(json["keys"][0].get("d").is_none());
        let again = self::signer(7).jwks();
        assert_eq!(again, jwks);
        assert_ne!(self::signer(8).jwks().keys[0].kid, key.kid);
    }

    fn step_up(at: OffsetDateTime) -> StepUpClaims {
        StepUpClaims::issue(at, Uuid::from_u128(1), Uuid::from_u128(2))
    }

    #[test]
    fn f14_r07_step_up_token_round_trip_and_five_minutes() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let expected = step_up(now());
        let token = signer.sign_step_up(&expected).unwrap();

        assert_eq!(verifier.verify_step_up(&token, now()).unwrap(), expected);
        assert_eq!(expected.exp - expected.iat, 300);
        assert_eq!(expected.purpose, "step_up");
        let late = now() + Duration::seconds(STEP_UP_TTL_SECS + LEEWAY_SECS + 1);
        assert_eq!(
            verifier.verify_step_up(&token, late),
            Err(VerifyError::Expired)
        );
    }

    #[test]
    fn f14_r07_step_up_and_access_tokens_are_not_interchangeable() {
        let signer = signer(7);
        let verifier = AccessTokenVerifier::from_jwks(&signer.jwks());
        let access = signer.sign(&claims(now())).unwrap();
        let proof = signer.sign_step_up(&step_up(now())).unwrap();

        assert_eq!(
            verifier.verify_step_up(&access, now()),
            Err(VerifyError::Malformed)
        );
        assert_eq!(verifier.verify(&proof, now()), Err(VerifyError::Malformed));
        assert_eq!(
            jsonwebtoken::decode_header(&proof).unwrap().typ.as_deref(),
            Some("stepup+jwt")
        );
    }

    #[test]
    fn f14_r07_an_access_token_without_the_second_factor_claim_has_none() {
        let mut json = serde_json::to_value(claims(now())).unwrap();
        assert_eq!(json["mfa"], false);
        json.as_object_mut().unwrap().remove("mfa");

        let read: AccessClaims = serde_json::from_value(json).unwrap();

        assert!(!read.mfa);
    }

    #[test]
    fn role_names_are_lower_case_in_json() {
        assert_eq!(
            serde_json::to_string(&Role::Moderator).unwrap(),
            "\"moderator\""
        );
        assert_eq!(Role::parse("admin"), Some(Role::Admin));
        assert_eq!(Role::parse("Admin"), None);
    }
}
