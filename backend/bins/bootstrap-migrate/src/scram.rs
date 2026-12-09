//! Client-side SCRAM-SHA-256 password verifiers (RFC 5802 / RFC 7677), the format PostgreSQL stores in
//! `pg_authid.rolpassword` and what libpq `PQencryptPasswordConn` / `psql \password` send:
//!
//! `SCRAM-SHA-256$<iterations>:<base64 salt>$<base64 StoredKey>:<base64 ServerKey>`
//!
//! `ALTER ROLE … PASSWORD '<verifier>'` stores it as-is, so the plaintext never reaches the server (or its
//! `log_statement = ddl` log, issue 2026-12-09_0300 §3).

use std::num::NonZeroU32;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hmac, pbkdf2};

/// PostgreSQL's default `scram_iterations`.
pub const ITERATIONS: u32 = 4096;
pub const SALT_LEN: usize = 16;

/// PostgreSQL applies SASLprep to the password and falls back to the raw bytes when SASLprep refuses it
/// (`pg_saslprep`); the same here, so the verifier matches what the server computes at login.
fn prepare(password: &str) -> String {
    stringprep::saslprep(password).map_or_else(|_| password.to_owned(), |p| p.into_owned())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data)
}

/// (StoredKey, ServerKey) for `password` with `salt`.
pub fn keys(password: &str, salt: &[u8], iterations: NonZeroU32) -> ([u8; 32], [u8; 32]) {
    let mut salted = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        salt,
        prepare(password).as_bytes(),
        &mut salted,
    );
    let client_key = hmac_sha256(&salted, b"Client Key");
    let mut stored = [0u8; 32];
    stored.copy_from_slice(digest::digest(&digest::SHA256, client_key.as_ref()).as_ref());
    let mut server = [0u8; 32];
    server.copy_from_slice(hmac_sha256(&salted, b"Server Key").as_ref());
    (stored, server)
}

/// The verifier text for `password` with a given salt (deterministic; tests).
pub fn verifier_with_salt(password: &str, salt: &[u8], iterations: NonZeroU32) -> String {
    let (stored, server) = keys(password, salt, iterations);
    format!(
        "SCRAM-SHA-256${iterations}:{}${}:{}",
        B64.encode(salt),
        B64.encode(stored),
        B64.encode(server)
    )
}

/// A verifier with a fresh random salt. Fails only if the system RNG fails.
pub fn verifier(password: &str) -> Result<String, ring::error::Unspecified> {
    let mut salt = [0u8; SALT_LEN];
    SystemRandom::new().fill(&mut salt)?;
    let iterations = NonZeroU32::new(ITERATIONS).ok_or(ring::error::Unspecified)?;
    Ok(verifier_with_salt(password, &salt, iterations))
}

/// True if `text` has the verifier shape and only characters that are safe inside a SQL string literal
/// (base64 alphabet, `$`, `:`, digits): checked before it is put into `ALTER ROLE … PASSWORD '…'`.
pub fn is_safe_verifier(text: &str) -> bool {
    text.starts_with("SCRAM-SHA-256$")
        && text.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'$' | b':' | b'+' | b'/' | b'=' | b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7677 §3 exchange (user "user", password "pencil"): the keys derived here must reproduce the
    /// client proof and the server signature of the RFC.
    #[test]
    fn rfc7677_test_vector() {
        let salt = B64.decode("W22ZaJ0SNY7soEsUEjb6gQ==").unwrap();
        let (stored, server) = keys("pencil", &salt, NonZeroU32::new(4096).unwrap());
        let auth_message = "n=user,r=rOprNGfwEbeRWgbNEkqO,\
            r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096,\
            c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0";

        let server_signature = hmac_sha256(&server, auth_message.as_bytes());
        assert_eq!(
            B64.encode(server_signature.as_ref()),
            "6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4="
        );

        // ClientKey = ClientProof XOR HMAC(StoredKey, AuthMessage); SHA256(ClientKey) must be StoredKey.
        let proof = B64
            .decode("dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ=")
            .unwrap();
        let signature = hmac_sha256(&stored, auth_message.as_bytes());
        let client_key: Vec<u8> = proof
            .iter()
            .zip(signature.as_ref())
            .map(|(a, b)| a ^ b)
            .collect();
        assert_eq!(
            digest::digest(&digest::SHA256, &client_key).as_ref(),
            stored
        );
    }

    #[test]
    fn verifier_shape_random_salt_no_plaintext() {
        let a = verifier("synthetic-password-0001").unwrap();
        let b = verifier("synthetic-password-0001").unwrap();
        assert_ne!(a, b, "fresh salt every time");
        for v in [&a, &b] {
            assert!(v.starts_with("SCRAM-SHA-256$4096:"), "{v}");
            assert!(!v.contains("synthetic-password"));
            assert!(is_safe_verifier(v), "{v}");
            let parts: Vec<&str> = v
                .trim_start_matches("SCRAM-SHA-256$")
                .split(['$', ':'])
                .collect();
            assert_eq!(parts.len(), 4);
            assert_eq!(B64.decode(parts[1]).unwrap().len(), SALT_LEN);
            assert_eq!(B64.decode(parts[2]).unwrap().len(), 32);
            assert_eq!(B64.decode(parts[3]).unwrap().len(), 32);
        }
    }

    #[test]
    fn unsafe_text_is_refused() {
        assert!(!is_safe_verifier("plain-password"));
        assert!(!is_safe_verifier("SCRAM-SHA-256$4096:a'b$c:d"));
        assert!(!is_safe_verifier("SCRAM-SHA-256$4096:a b$c:d"));
    }
}
