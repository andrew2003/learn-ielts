//! Keys of the service. One master secret gives independent keys through HMAC with a fixed
//! label each: for sign-in codes, the token signing key, the authenticator secrets at rest and
//! the recovery codes.

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use common::auth::AccessTokenSigner;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::domain::random::RandomSource;

const OTP_LABEL: &[u8] = b"otp-hmac";
const SIGNING_SEED_LABEL: &[u8] = b"ed25519-seed";
const TOTP_SECRET_LABEL: &[u8] = b"totp-secret";
const RECOVERY_CODE_LABEL: &[u8] = b"recovery-code";
pub const MASTER_KEY_BYTES: usize = 32;
pub const NONCE_BYTES: usize = 12;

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
    totp_cipher: ChaCha20Poly1305,
    recovery_mac: HmacSha256,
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
        let totp_key = derive(master, TOTP_SECRET_LABEL)?;
        let recovery_key = derive(master, RECOVERY_CODE_LABEL)?;
        let mac = |key: &[u8]| HmacSha256::new_from_slice(key).map_err(|_| KeyError::Unusable);
        Ok(Self {
            otp_mac: mac(&otp_key)?,
            signer: AccessTokenSigner::from_seed(seed),
            totp_cipher: <ChaCha20Poly1305 as chacha20poly1305::KeyInit>::new(&Key::from(totp_key)),
            recovery_mac: mac(&recovery_key)?,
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

    /// Encrypts an authenticator secret; it can only be read back for the same person. A nonce
    /// must never be used twice.
    pub fn seal_secret(
        &self,
        user_id: Uuid,
        nonce: [u8; NONCE_BYTES],
        secret: &[u8],
    ) -> Result<Vec<u8>, KeyError> {
        let payload = Payload {
            msg: secret,
            aad: user_id.as_bytes(),
        };
        self.totp_cipher
            .encrypt(&Nonce::from(nonce), payload)
            .map_err(|_| KeyError::Unusable)
    }

    pub fn open_secret(
        &self,
        user_id: Uuid,
        nonce: &[u8],
        sealed: &[u8],
    ) -> Result<Vec<u8>, KeyError> {
        let nonce = <[u8; NONCE_BYTES]>::try_from(nonce).map_err(|_| KeyError::Unusable)?;
        let payload = Payload {
            msg: sealed,
            aad: user_id.as_bytes(),
        };
        self.totp_cipher
            .decrypt(&Nonce::from(nonce), payload)
            .map_err(|_| KeyError::Unusable)
    }

    /// What is stored of a recovery code.
    pub fn recovery_hmac(&self, user_id: Uuid, code: &str) -> Vec<u8> {
        let mut mac = self.recovery_mac.clone();
        mac.update(user_id.as_bytes());
        mac.update(code.as_bytes());
        mac.finalize().into_bytes().to_vec()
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
    fn f14_r07_a_secret_opens_only_for_its_owner_and_key() {
        let (owner, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let nonce = [3u8; NONCE_BYTES];
        let sealed = keys(1).seal_secret(owner, nonce, b"secret bytes").unwrap();

        assert_eq!(
            keys(1).open_secret(owner, &nonce, &sealed).unwrap(),
            b"secret bytes"
        );
        assert!(keys(1).open_secret(other, &nonce, &sealed).is_err());
        assert!(keys(2).open_secret(owner, &nonce, &sealed).is_err());
        assert!(keys(1).open_secret(owner, &nonce[..4], &sealed).is_err());
        assert_ne!(
            keys(1).recovery_hmac(owner, "abcd"),
            keys(1).recovery_hmac(other, "abcd")
        );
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
