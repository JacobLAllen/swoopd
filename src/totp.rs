//! Time-based one-time passwords (RFC 6238) and recovery codes.
//!
//! The implementation is self-contained: SHA-1, HMAC-SHA1, and base32 are
//! small enough to keep here so two-factor login needs no extra crates.

use crate::util::random_lower;
use chrono::{DateTime, Utc};
use rand::rngs::OsRng;
use rand::RngCore;

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// TOTP settings shared with every authenticator app.
pub const STEP_SECONDS: i64 = 30;
pub const DIGITS: u32 = 6;
/// Accept the previous and next step to allow for small clock differences.
const DRIFT_STEPS: i64 = 1;
/// How long a password-checked login challenge stays valid.
pub const CHALLENGE_SECONDS: i64 = 300;
pub const RECOVERY_CODE_COUNT: usize = 10;
const RECOVERY_CODE_LENGTH: usize = 10;
const RECOVERY_ALPHABET: &str = "abcdefghijkmnpqrstuvwxyz23456789";

/// Create a new random 160-bit TOTP secret in base32 (no padding).
pub fn generate_secret() -> String {
    let mut bytes = [0u8; 20];
    OsRng.fill_bytes(&mut bytes);
    base32_encode(&bytes)
}

pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 8 / 5 + 1);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32_ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32_ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

pub fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for ch in input.chars() {
        if matches!(ch, '=' | ' ' | '-' | '\t' | '\r' | '\n') {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let value = match upper {
            'A'..='Z' => upper as u32 - 'A' as u32,
            '2'..='7' => upper as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Six-digit code for one time step.
pub fn code_at(secret: &[u8], step: u64) -> String {
    let digest = hmac_sha1(secret, &step.to_be_bytes());
    let offset = (digest[19] & 0x0f) as usize;
    let binary = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    let modulus = 10u32.pow(DIGITS);
    format!("{:0width$}", binary % modulus, width = DIGITS as usize)
}

/// Code for the current time step. Used by tests.
#[cfg(test)]
pub fn code_now(secret_base32: &str, now: DateTime<Utc>) -> Option<String> {
    let secret = base32_decode(secret_base32)?;
    let step = now.timestamp().div_euclid(STEP_SECONDS);
    if step < 0 {
        return None;
    }
    Some(code_at(&secret, step as u64))
}

/// Check `code` with one step of clock drift on each side. Returns the matched
/// step. Steps at or before `last_used` are refused, so a code cannot be used
/// twice even if it is still inside its 30-second window.
pub fn verify(
    secret_base32: &str,
    code: &str,
    now: DateTime<Utc>,
    last_used: Option<i64>,
) -> Option<i64> {
    let secret = base32_decode(secret_base32)?;
    let code = normalize_code(code);
    if code.len() != DIGITS as usize || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let step = now.timestamp().div_euclid(STEP_SECONDS);
    // Newest step first so the current code wins if two steps would match.
    let mut matched = None;
    for delta in (0..=DRIFT_STEPS).rev().chain((1..=DRIFT_STEPS).map(|d| -d)) {
        let candidate = step + delta;
        if candidate < 0 {
            continue;
        }
        let expected = code_at(&secret, candidate as u64);
        if constant_time_eq(expected.as_bytes(), code.as_bytes()) {
            matched = Some(candidate);
            break;
        }
    }
    match matched {
        Some(step) if last_used.is_none_or(|last| step > last) => Some(step),
        _ => None,
    }
}

pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Plain recovery codes such as `abcde-fghij`. Shown once after setup.
pub fn generate_recovery_codes() -> Vec<String> {
    (0..RECOVERY_CODE_COUNT)
        .map(|_| {
            let raw: String = random_lower(RECOVERY_CODE_LENGTH);
            format!("{}-{}", &raw[..5], &raw[5..])
        })
        .collect()
}

/// Lowercase letters and digits only, so `ABCDE-FGHIJ` and `abcde fghij` match.
pub fn normalize_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|c| RECOVERY_ALPHABET.contains(c.to_ascii_lowercase()))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `otpauth://` address that authenticator apps understand.
pub fn otpauth_url(issuer: &str, account: &str, secret: &str) -> String {
    let issuer = issuer.trim();
    let issuer = if issuer.is_empty() { "Swoopd" } else { issuer };
    let label = format!(
        "{}:{}",
        urlencoding::encode(issuer),
        urlencoding::encode(account)
    );
    format!(
        "otpauth://totp/{label}?secret={secret}&issuer={}&algorithm=SHA1&digits={DIGITS}&period={STEP_SECONDS}",
        urlencoding::encode(issuer)
    )
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/* -------------------------------------------------------------- SHA-1 -- */

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (index, word) in chunk.chunks_exact(4).enumerate() {
            words[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) =
            (state[0], state[1], state[2], state[3], state[4]);
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend(block.iter().map(|byte| byte ^ 0x36));
    inner.extend_from_slice(message);
    let inner_hash = sha1(&inner);
    let mut outer = Vec::with_capacity(84);
    outer.extend(block.iter().map(|byte| byte ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    sha1(&outer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn sha1_matches_known_vectors() {
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            hex(&sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn hmac_sha1_matches_rfc2202() {
        let key = [0x0bu8; 20];
        assert_eq!(
            hex(&hmac_sha1(&key, b"Hi There")),
            "b617318655057264e28bc0b6fb378c8ef146be00"
        );
        let long_key = [0xaau8; 80];
        assert_eq!(
            hex(&hmac_sha1(
                &long_key,
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "aa4ae5e15272d00e95705637ce8a3b55ed402112"
        );
    }

    #[test]
    fn base32_round_trips() {
        let secret = b"12345678901234567890";
        let encoded = base32_encode(secret);
        assert_eq!(encoded, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(base32_decode(&encoded).expect("decode"), secret);
        assert_eq!(base32_decode("gezd gnbv gy3t qojq gezd gnbv gy3t qojq").expect("decode"), secret);
        assert!(base32_decode("not base 32!").is_none());
    }

    #[test]
    fn totp_matches_rfc6238_sha1_vectors() {
        // RFC 6238 uses the ASCII secret "12345678901234567890" and 8 digits.
        // We return the last 6 digits of the same truncated value.
        let secret = base32_encode(b"12345678901234567890");
        let cases: [(i64, &str); 5] = [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ];
        for (unix, expected) in cases {
            let now = Utc.timestamp_opt(unix, 0).single().expect("timestamp");
            assert_eq!(code_now(&secret, now).as_deref(), Some(expected), "at {unix}");
        }
    }

    #[test]
    fn verify_accepts_drift_and_rejects_replay() {
        let secret = generate_secret();
        let now = Utc.timestamp_opt(1_700_000_000, 0).single().expect("timestamp");
        let step = now.timestamp() / STEP_SECONDS;
        let bytes = base32_decode(&secret).expect("secret");
        let current = code_at(&bytes, step as u64);
        let previous = code_at(&bytes, (step - 1) as u64);
        let next = code_at(&bytes, (step + 1) as u64);
        let far = code_at(&bytes, (step + 3) as u64);

        assert_eq!(verify(&secret, &current, now, None), Some(step));
        assert_eq!(verify(&secret, &previous, now, None), Some(step - 1));
        assert_eq!(verify(&secret, &next, now, None), Some(step + 1));
        assert_eq!(verify(&secret, &far, now, None), None);
        assert_eq!(verify(&secret, "000000", now, None), None);
        assert_eq!(verify(&secret, "abcdef", now, None), None);
        // Spaces and dashes are ignored, as authenticator apps sometimes show them.
        let spaced = format!("{} {}", &current[..3], &current[3..]);
        assert_eq!(verify(&secret, &spaced, now, None), Some(step));
        // The same code cannot be used again once its step was recorded.
        assert_eq!(verify(&secret, &current, now, Some(step)), None);
        assert_eq!(verify(&secret, &next, now, Some(step)), Some(step + 1));
    }

    #[test]
    fn recovery_codes_are_unique_and_normalize() {
        let codes = generate_recovery_codes();
        assert_eq!(codes.len(), RECOVERY_CODE_COUNT);
        let mut seen = std::collections::HashSet::new();
        for code in &codes {
            assert_eq!(code.len(), 11, "{code}");
            assert!(code.contains('-'));
            let normalized = normalize_recovery_code(code);
            assert_eq!(normalized.len(), RECOVERY_CODE_LENGTH);
            assert!(seen.insert(normalized), "duplicate recovery code");
        }
        assert_eq!(
            normalize_recovery_code(" ABCDE-FGHIJ "),
            "abcdefghij"
        );
    }

    #[test]
    fn otpauth_url_encodes_issuer_and_account() {
        let url = otpauth_url("Swoopd Files", "jane@example.com", "ABC234");
        assert!(url.starts_with("otpauth://totp/Swoopd%20Files:jane%40example.com?secret=ABC234"));
        assert!(url.contains("issuer=Swoopd%20Files"));
        assert!(url.contains("digits=6"));
        assert!(url.contains("period=30"));
    }
}
