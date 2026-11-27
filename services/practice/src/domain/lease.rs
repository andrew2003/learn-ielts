//! The lease token: who may write to an attempt. The token is random, shown once, and only its
//! SHA-256 is kept.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub const PREFIX: &str = "ls_";
const TOKEN_BYTES: usize = 32;

/// `ls_` and 32 random bytes in base64url. `None` when the system has no randomness.
pub fn new_token() -> Option<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).ok()?;
    Some(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

pub fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Constant time. A token that is not ours (any length, any text) simply does not match.
pub fn matches(token: &str, stored_hash: &[u8]) -> bool {
    let candidate = hash(token);
    candidate.ct_eq(stored_hash).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_prefixed_and_matched_by_hash() {
        let first = new_token().unwrap();
        let second = new_token().unwrap();
        assert_ne!(first, second);
        assert!(first.starts_with("ls_"));
        assert_eq!(first.len(), 3 + 43);
        let stored = hash(&first);
        assert_eq!(stored.len(), 32);
        assert!(matches(&first, &stored));
        assert!(!matches(&second, &stored));
        assert!(!matches("", &stored));
        assert!(!matches(&"x".repeat(100_000), &stored));
    }
}
