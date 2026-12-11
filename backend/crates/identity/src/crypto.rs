//! Random tokens, SHA-256, PKCE and the CSRF token derivation.
//!
//! Tokens are 256-bit (AC-S2, T-0040 G7) from the OS CSPRNG, base64url without padding (43 chars).
//! The database only ever sees their SHA-256.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};

/// Length of a base64url-encoded 32-byte token.
pub const TOKEN_LEN: usize = 43;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the system random generator failed")]
pub struct RandomUnavailable;

/// A fresh 256-bit random token, base64url (no padding).
pub fn random_token() -> Result<String, RandomUnavailable> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| RandomUnavailable)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// SHA-256 of `input`.
pub fn sha256(input: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(digest::digest(&digest::SHA256, input).as_ref());
    out
}

/// RFC 7636 S256 code challenge of `verifier`.
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()))
}

/// The CSRF token that belongs to a cookie token (session or pre-session): SHA-256 over a fixed
/// label and the token. Stateless: the server recomputes it from the HttpOnly cookie, a page on
/// another origin can read neither (AC-C1–C3). It changes whenever the session token rotates.
pub fn csrf_token_for(cookie_token: &str) -> String {
    let mut input = Vec::with_capacity(cookie_token.len() + 16);
    input.extend_from_slice(b"datropix-csrf-v1:");
    input.extend_from_slice(cookie_token.as_bytes());
    URL_SAFE_NO_PAD.encode(sha256(&input))
}

/// Constant-time equality of two byte strings (the length is not secret).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// True when `presented` is the CSRF token of `cookie_token`.
pub fn csrf_matches(cookie_token: &str, presented: &str) -> bool {
    constant_time_eq(
        csrf_token_for(cookie_token).as_bytes(),
        presented.as_bytes(),
    )
}

/// True for a string shaped like [`random_token`]'s output (cookie values are client input).
pub fn is_token_shape(value: &str) -> bool {
    value.len() == TOKEN_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_256_bit_and_distinct() {
        let a = random_token().unwrap();
        let b = random_token().unwrap();
        assert_eq!(a.len(), TOKEN_LEN);
        assert!(is_token_shape(&a));
        assert_ne!(a, b);
        assert_eq!(URL_SAFE_NO_PAD.decode(&a).unwrap().len(), 32);
    }

    #[test]
    fn pkce_matches_rfc7636_appendix_b() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn csrf_token_is_bound_to_the_cookie_token() {
        let token = random_token().unwrap();
        let csrf = csrf_token_for(&token);
        assert!(csrf_matches(&token, &csrf));
        assert!(!csrf_matches(&random_token().unwrap(), &csrf));
        assert!(!csrf_matches(&token, ""));
        assert!(!csrf_matches(&token, &token));
        assert_ne!(csrf, token);
    }

    #[test]
    fn token_shape() {
        assert!(!is_token_shape("short"));
        assert!(!is_token_shape(&"a".repeat(42)));
        assert!(!is_token_shape(&format!("{}=", "a".repeat(42))));
        assert!(is_token_shape(&"a".repeat(43)));
    }
}
