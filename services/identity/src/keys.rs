//! Keys of the service. One master secret gives two independent keys through HMAC with a fixed
//! label each: one hashes sign-in codes, one is the seed of the token signing key.

use common::auth::AccessTokenSigner;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::domain::random::RandomSource;

const OTP_LABEL: &[u8] = b"otp-hmac";
const SIGNING_SEED_LABEL: &[u8] = b"ed25519-seed";
pub const MASTER_KEY_BYTES: usize = 32;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("the key material cannot be used")]
    Unusable,
    #[error("no random bytes are available")]
    NoRandom,
}

pub struct IdentityKeys {
    otp_mac: HmacSha256,
    signer: AccessTokenSigner,
}

impl std::fmt::Debug for IdentityKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IdentityKeys(<hidden>)")
    }
}

fn derive(master: &[u8], label: &[u8]) -> Result<[u8; 32], KeyError> {
    let mut mac = HmacSha256::new_from_slice(master).map_err(|_| KeyError::Unusable)?;
    mac.update(label);
    let bytes = mac.finalize().into_bytes();
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| KeyError::Unusable)
}

impl IdentityKeys {
    pub fn from_master(master: &[u8; MASTER_KEY_BYTES]) -> Result<Self, KeyError> {
        let otp_key = derive(master, OTP_LABEL)?;
        let seed = derive(master, SIGNING_SEED_LABEL)?;
        Ok(Self {
            otp_mac: HmacSha256::new_from_slice(&otp_key).map_err(|_| KeyError::Unusable)?,
            signer: AccessTokenSigner::from_seed(seed),
        })
    }

    /// A key for this run only (development): restarts invalidate access tokens and pending codes.
    pub fn random(random: &dyn RandomSource) -> Result<Self, KeyError> {
        let mut master = [0u8; MASTER_KEY_BYTES];
        if !random.fill(&mut master) {
            return Err(KeyError::NoRandom);
        }
        Self::from_master(&master)
    }

    pub fn signer(&self) -> &AccessTokenSigner {
        &self.signer
    }

    /// `HMAC-SHA256(otp key, challenge_id ":" email ":" code)`. A six-digit code is only safe
    /// to store because this key is not in the database.
    pub fn code_hmac(&self, challenge_id: Uuid, email: &str, code: &str) -> Vec<u8> {
        let mut mac = self.otp_mac.clone();
        mac.update(challenge_id.to_string().as_bytes());
        mac.update(b":");
        mac.update(email.as_bytes());
        mac.update(b":");
        mac.update(code.as_bytes());
        mac.finalize().into_bytes().to_vec()
    }

    pub fn code_matches(&self, stored: &[u8], challenge_id: Uuid, email: &str, code: &str) -> bool {
        let expected = self.code_hmac(challenge_id, email, code);
        bool::from(expected.as_slice().ct_eq(stored))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(byte: u8) -> IdentityKeys {
        IdentityKeys::from_master(&[byte; MASTER_KEY_BYTES]).unwrap()
    }

    #[test]
    fn code_hash_depends_on_challenge_email_code_and_key() {
        let id = Uuid::from_u128(1);
        let base = keys(1).code_hmac(id, "a@b.test", "123456");
        assert_eq!(base.len(), 32);
        assert_eq!(base, keys(1).code_hmac(id, "a@b.test", "123456"));
        assert_ne!(base, keys(2).code_hmac(id, "a@b.test", "123456"));
        assert_ne!(
            base,
            keys(1).code_hmac(Uuid::from_u128(2), "a@b.test", "123456")
        );
        assert_ne!(base, keys(1).code_hmac(id, "c@b.test", "123456"));
        assert_ne!(base, keys(1).code_hmac(id, "a@b.test", "123457"));
    }

    #[test]
    fn code_matches_only_the_right_code() {
        let id = Uuid::from_u128(1);
        let keys = keys(1);
        let stored = keys.code_hmac(id, "a@b.test", "123456");
        assert!(keys.code_matches(&stored, id, "a@b.test", "123456"));
        assert!(!keys.code_matches(&stored, id, "a@b.test", "654321"));
        assert!(!keys.code_matches(&stored[..16], id, "a@b.test", "123456"));
    }

    #[test]
    fn the_two_derived_keys_differ_and_depend_on_the_master() {
        let master = [9u8; 32];
        assert_ne!(
            derive(&master, OTP_LABEL).unwrap(),
            derive(&master, SIGNING_SEED_LABEL).unwrap()
        );
        assert_ne!(
            derive(&master, OTP_LABEL).unwrap(),
            derive(&[8u8; 32], OTP_LABEL).unwrap()
        );
        assert_eq!(keys(3).signer().jwks(), keys(3).signer().jwks());
        assert_ne!(keys(3).signer().kid(), keys(4).signer().kid());
    }
}
