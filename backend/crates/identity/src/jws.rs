//! Compact JWS parsing and signature verification against one JWK (ADR-0017 D2.3).
//!
//! `alg` allow-list: asymmetric only — RS256, PS256, ES256. `none` and every HMAC algorithm are
//! refused before any key is looked at. The key must match the algorithm's key type, and when the
//! JWK names an `alg` or a `use`, they must agree.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{self, RsaPublicKeyComponents, UnparsedPublicKey};
use serde::Deserialize;
use serde_json::Value;

/// The accepted signature algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alg {
    Rs256,
    Ps256,
    Es256,
}

impl Alg {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "RS256" => Some(Alg::Rs256),
            "PS256" => Some(Alg::Ps256),
            "ES256" => Some(Alg::Es256),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Alg::Rs256 => "RS256",
            Alg::Ps256 => "PS256",
            Alg::Es256 => "ES256",
        }
    }
}

/// Why a JWS was refused. Never carries token content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JwsError {
    #[error("not a compact JWS")]
    Malformed,
    #[error("algorithm not allowed")]
    AlgorithmNotAllowed,
    #[error("no key id")]
    MissingKeyId,
    #[error("unknown key id")]
    UnknownKey,
    #[error("key does not fit the algorithm")]
    KeyMismatch,
    #[error("bad signature")]
    BadSignature,
}

/// A parsed, NOT yet verified compact JWS.
#[derive(Debug)]
pub struct UnverifiedJws<'a> {
    pub alg: Alg,
    pub kid: String,
    pub typ: Option<String>,
    signing_input: &'a str,
    signature: Vec<u8>,
    payload: Vec<u8>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
    typ: Option<String>,
    crit: Option<Value>,
}

/// Splits and decodes `token`; checks the header (alg allow-list, `kid` present, no `crit`).
pub fn parse(token: &str) -> Result<UnverifiedJws<'_>, JwsError> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(JwsError::Malformed);
    };
    let header_bytes = URL_SAFE_NO_PAD
        .decode(header)
        .map_err(|_| JwsError::Malformed)?;
    let header: Header = serde_json::from_slice(&header_bytes).map_err(|_| JwsError::Malformed)?;
    let alg = Alg::parse(&header.alg).ok_or(JwsError::AlgorithmNotAllowed)?;
    // No extension we understand: a token that requires one is refused (RFC 7515 §4.1.11).
    if header.crit.is_some() {
        return Err(JwsError::Malformed);
    }
    let kid = header
        .kid
        .filter(|kid| !kid.is_empty())
        .ok_or(JwsError::MissingKeyId)?;
    let payload = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| JwsError::Malformed)?;
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| JwsError::Malformed)?;
    let signing_input_len = header_bytes_len(token);
    Ok(UnverifiedJws {
        alg,
        kid,
        typ: header.typ,
        signing_input: &token[..signing_input_len],
        signature,
        payload,
    })
}

/// Length of `header.payload` (the signing input) inside a compact token.
fn header_bytes_len(token: &str) -> usize {
    token.rfind('.').unwrap_or(0)
}

/// One public key of the realm JWKS.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Jwk {
    pub kid: Option<String>,
    pub kty: String,
    pub alg: Option<String>,
    #[serde(rename = "use")]
    pub key_use: Option<String>,
    // RSA
    pub n: Option<String>,
    pub e: Option<String>,
    // EC
    pub crv: Option<String>,
    pub x: Option<String>,
    pub y: Option<String>,
}

impl UnverifiedJws<'_> {
    /// Verifies the signature with `key` and returns the payload bytes.
    pub fn verify(self, key: &Jwk) -> Result<Vec<u8>, JwsError> {
        if key.key_use.as_deref().is_some_and(|u| u != "sig")
            || key.alg.as_deref().is_some_and(|a| a != self.alg.name())
        {
            return Err(JwsError::KeyMismatch);
        }
        let message = self.signing_input.as_bytes();
        let result = match self.alg {
            Alg::Rs256 | Alg::Ps256 => {
                let (Some(n), Some(e)) = (b64(&key.n), b64(&key.e)) else {
                    return Err(JwsError::KeyMismatch);
                };
                if key.kty != "RSA" {
                    return Err(JwsError::KeyMismatch);
                }
                let params = if self.alg == Alg::Rs256 {
                    &signature::RSA_PKCS1_2048_8192_SHA256
                } else {
                    &signature::RSA_PSS_2048_8192_SHA256
                };
                RsaPublicKeyComponents { n, e }.verify(params, message, &self.signature)
            }
            Alg::Es256 => {
                let (Some(x), Some(y)) = (b64(&key.x), b64(&key.y)) else {
                    return Err(JwsError::KeyMismatch);
                };
                if key.kty != "EC"
                    || key.crv.as_deref() != Some("P-256")
                    || x.len() != 32
                    || y.len() != 32
                {
                    return Err(JwsError::KeyMismatch);
                }
                let mut point = Vec::with_capacity(65);
                point.push(0x04);
                point.extend_from_slice(&x);
                point.extend_from_slice(&y);
                UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, point)
                    .verify(message, &self.signature)
            }
        };
        result.map_err(|_| JwsError::BadSignature)?;
        Ok(self.payload)
    }
}

fn b64(value: &Option<String>) -> Option<Vec<u8>> {
    value
        .as_deref()
        .and_then(|v| URL_SAFE_NO_PAD.decode(v).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::SigningKey;

    #[test]
    fn signed_token_verifies_and_tampering_fails() {
        let key = SigningKey::generate("k1");
        let token = key.sign(&serde_json::json!({"sub": "a"}));
        let payload = parse(&token).unwrap().verify(&key.jwk()).unwrap();
        assert_eq!(payload, br#"{"sub":"a"}"#);

        // Payload swapped, signature kept.
        let mut parts: Vec<&str> = token.split('.').collect();
        let other = URL_SAFE_NO_PAD.encode(br#"{"sub":"b"}"#);
        parts[1] = &other;
        let forged = parts.join(".");
        assert_eq!(
            parse(&forged).unwrap().verify(&key.jwk()).unwrap_err(),
            JwsError::BadSignature
        );
        // Another key with the same kid.
        let impostor = SigningKey::generate("k1");
        assert_eq!(
            parse(&token).unwrap().verify(&impostor.jwk()).unwrap_err(),
            JwsError::BadSignature
        );
    }

    #[test]
    fn alg_allow_list() {
        for alg in ["none", "HS256", "HS512", "RS384", "ES384", "EdDSA", ""] {
            let header = URL_SAFE_NO_PAD.encode(format!(r#"{{"alg":"{alg}","kid":"k1"}}"#));
            let token = format!("{header}.e30.");
            assert_eq!(
                parse(&token).unwrap_err(),
                JwsError::AlgorithmNotAllowed,
                "{alg}"
            );
        }
    }

    #[test]
    fn header_rules() {
        let no_kid = format!("{}.e30.AA", URL_SAFE_NO_PAD.encode(r#"{"alg":"ES256"}"#));
        assert_eq!(parse(&no_kid).unwrap_err(), JwsError::MissingKeyId);
        let crit = format!(
            "{}.e30.AA",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"ES256","kid":"k","crit":["b64"]}"#)
        );
        assert_eq!(parse(&crit).unwrap_err(), JwsError::Malformed);
        for bad in ["", "a.b", "a.b.c.d", "!!.e30.AA"] {
            assert_eq!(parse(bad).unwrap_err(), JwsError::Malformed, "{bad}");
        }
    }

    #[test]
    fn key_must_fit_the_algorithm() {
        let key = SigningKey::generate("k1");
        let token = key.sign(&serde_json::json!({}));
        let mut wrong_alg = key.jwk();
        wrong_alg.alg = Some("RS256".into());
        assert_eq!(
            parse(&token).unwrap().verify(&wrong_alg).unwrap_err(),
            JwsError::KeyMismatch
        );
        let mut enc = key.jwk();
        enc.key_use = Some("enc".into());
        assert_eq!(
            parse(&token).unwrap().verify(&enc).unwrap_err(),
            JwsError::KeyMismatch
        );
        let mut rsa = key.jwk();
        rsa.kty = "RSA".into();
        assert_eq!(
            parse(&token).unwrap().verify(&rsa).unwrap_err(),
            JwsError::KeyMismatch
        );
    }
}
