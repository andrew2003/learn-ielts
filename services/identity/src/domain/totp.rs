//! Time-based one-time codes (RFC 6238: HMAC-SHA1, six digits, 30-second steps), the base32
//! form an authenticator app reads, and the URL that carries the secret to it.

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use subtle::ConstantTimeEq;
use time::OffsetDateTime;

pub const SECRET_BYTES: usize = 20;
pub const STEP_SECS: i64 = 30;
const DIGITS: u32 = 6;
/// Steps before and after the current one that are accepted, for a phone with a wrong clock.
const DRIFT_STEPS: i64 = 1;
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const ISSUER: &str = "Learn%20IELTS";

/// The RFC 4226 code of `counter`. `None` only if the key cannot be used.
fn hotp(secret: &[u8], counter: u64, digits: u32) -> Option<String> {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).ok()?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest.last()? & 0x0f);
    let chosen = <[u8; 4]>::try_from(digest.get(offset..offset + 4)?).ok()?;
    let number = (u32::from_be_bytes(chosen) & 0x7fff_ffff) % 10u32.checked_pow(digits)?;
    Some(format!("{number:0width$}", width = digits as usize))
}

/// The latest step around `now` whose code is `code` and that is newer than `last_step`, so a
/// code, or an older one, never works a second time.
pub fn matching_step(
    secret: &[u8],
    code: &str,
    now: OffsetDateTime,
    last_step: i64,
) -> Option<i64> {
    let current = now.unix_timestamp().div_euclid(STEP_SECS);
    let mut found = None;
    for step in current - DRIFT_STEPS..=current + DRIFT_STEPS {
        let expected = hotp(secret, u64::try_from(step).ok()?, DIGITS)?;
        // Every candidate is compared in full, so the time taken says nothing about the code.
        let same = bool::from(expected.as_bytes().ct_eq(code.as_bytes()));
        if same && step > last_step {
            found = Some(step);
        }
    }
    found
}

pub fn is_code_format(text: &str) -> bool {
    text.len() == DIGITS as usize && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// RFC 4648 base32 without padding.
pub fn base32(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    let symbol = |index: u32| char::from(BASE32_ALPHABET[(index & 0x1f) as usize]);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            text.push(symbol(buffer >> bits));
        }
    }
    if bits > 0 {
        text.push(symbol(buffer << (5 - bits)));
    }
    text
}

fn percent_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// What the authenticator app scans.
pub fn otpauth_url(email: &str, secret: &[u8]) -> String {
    format!(
        "otpauth://totp/{ISSUER}:{}?secret={}&issuer={ISSUER}",
        percent_encode(email),
        base32(secret)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC_SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn f14_r07_totp_matches_rfc_6238() {
        for (time, code) in [
            (59u64, "94287082"),
            (1_111_111_109, "07081804"),
            (1_111_111_111, "14050471"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
            (20_000_000_000, "65353130"),
        ] {
            let step = time / 30;
            assert_eq!(hotp(RFC_SECRET, step, 8).as_deref(), Some(code), "{time}");
        }
    }

    #[test]
    fn f14_r07_a_step_is_accepted_once_and_only_nearby() {
        let now = OffsetDateTime::from_unix_timestamp(1_111_111_109).unwrap();
        let current = 1_111_111_109 / STEP_SECS;
        for shift in -2..=2 {
            let step = current + shift;
            let code = hotp(RFC_SECRET, u64::try_from(step).unwrap(), DIGITS).unwrap();
            let expected = (-DRIFT_STEPS..=DRIFT_STEPS)
                .contains(&shift)
                .then_some(step);
            assert_eq!(
                matching_step(RFC_SECRET, &code, now, 0),
                expected,
                "{shift}"
            );
            assert_eq!(matching_step(RFC_SECRET, &code, now, step), None);
        }
        assert_eq!(matching_step(RFC_SECRET, "", now, 0), None);
    }

    #[test]
    fn base32_matches_rfc_4648() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn the_url_escapes_the_address() {
        assert_eq!(
            otpauth_url("a+b@example.test", b"foobar"),
            "otpauth://totp/Learn%20IELTS:a%2Bb%40example.test?secret=MZXW6YTBOI&issuer=Learn%20IELTS"
        );
    }
}
