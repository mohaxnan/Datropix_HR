//! ID-token checks (ADR-0017 D2.3). Every check has a negative test (KC-1).
//!
//! Only the claims we need survive (D2.2): `sub`, `sid`, `auth_time`, `acr`, `email`,
//! `email_verified`, `identity_provider`. The token itself is dropped after this.

use chrono::{DateTime, TimeDelta, Utc};
use kernel::Pii;
use serde::Deserialize;
use serde_json::Value;

use crate::crypto::constant_time_eq;
use crate::jws;
use crate::keycloak::{Keycloak, KeycloakError};

/// Clock skew allowed on `exp` / `iat` / `nbf` (D2.3: at most 5 min).
pub const MAX_SKEW: TimeDelta = TimeDelta::minutes(5);

/// The realm's levels of authentication (`acr.loa.map` = `{"loa1":1,"loa2":2}`, realm baseline
/// T-0104; KC-2 asserts the strings). LoA 1 = password, LoA 2 = password + OTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loa {
    Password,
    PasswordAndOtp,
}

impl Loa {
    pub fn acr_value(self) -> &'static str {
        match self {
            Loa::Password => "loa1",
            Loa::PasswordAndOtp => "loa2",
        }
    }

    fn parse(acr: &str) -> Option<Self> {
        match acr {
            "loa1" => Some(Loa::Password),
            "loa2" => Some(Loa::PasswordAndOtp),
            _ => None,
        }
    }

    pub fn is_mfa(self) -> bool {
        self == Loa::PasswordAndOtp
    }
}

/// The claims we keep from a valid ID token.
#[derive(Debug, Clone)]
pub struct IdClaims {
    pub issuer: String,
    pub subject: String,
    /// Keycloak user-session id (back-channel logout and Admin API logout).
    pub sid: String,
    pub auth_time: DateTime<Utc>,
    pub acr: Loa,
    pub email: Option<Pii<String>>,
    pub email_verified: bool,
    /// Alias of the customer IdP that brokered this login, if any (D4.3).
    pub identity_provider: Option<String>,
}

/// Why an ID token was refused. Never carries token content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("signature: {0}")]
    Signature(#[from] jws::JwsError),
    #[error("keycloak: {0}")]
    Keycloak(#[from] KeycloakError),
    #[error("claims are not a JSON object of the expected shape")]
    Claims,
    #[error("wrong issuer")]
    Issuer,
    #[error("wrong audience")]
    Audience,
    #[error("expired")]
    Expired,
    #[error("issued in the future")]
    IssuedInFuture,
    #[error("not valid yet")]
    NotYetValid,
    #[error("nonce does not match")]
    Nonce,
    #[error("auth_time missing or invalid")]
    AuthTime,
    #[error("acr missing or not a pinned level")]
    Acr,
    #[error("sub or sid missing or invalid")]
    Subject,
}

#[derive(Deserialize)]
struct RawClaims {
    iss: String,
    aud: Value,
    azp: Option<String>,
    exp: i64,
    iat: i64,
    nbf: Option<i64>,
    nonce: Option<String>,
    auth_time: Option<i64>,
    acr: Option<String>,
    sub: String,
    sid: Option<String>,
    email: Option<String>,
    email_verified: Option<bool>,
    identity_provider: Option<String>,
}

/// What the claims must equal.
pub struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: &'a str,
    pub now: DateTime<Utc>,
}

/// Verifies `token` (signature with the realm JWKS, then every D2.3 claim check).
pub async fn validate(
    keycloak: &Keycloak,
    token: &str,
    expected: &Expected<'_>,
) -> Result<IdClaims, TokenError> {
    let unverified = jws::parse(token)?;
    let key = keycloak
        .signing_key(&unverified.kid)
        .await?
        .ok_or(jws::JwsError::UnknownKey)?;
    let payload = unverified.verify(&key)?;
    check_claims(&payload, expected)
}

/// The claim checks on a payload whose signature is already verified.
pub fn check_claims(payload: &[u8], expected: &Expected<'_>) -> Result<IdClaims, TokenError> {
    let raw: RawClaims = serde_json::from_slice(payload).map_err(|_| TokenError::Claims)?;
    if raw.iss != expected.issuer {
        return Err(TokenError::Issuer);
    }
    check_audience(&raw.aud, raw.azp.as_deref(), expected.client_id)?;
    let now = expected.now.timestamp();
    let skew = MAX_SKEW.num_seconds();
    if raw.exp <= now - skew {
        return Err(TokenError::Expired);
    }
    if raw.iat > now + skew {
        return Err(TokenError::IssuedInFuture);
    }
    if raw.nbf.is_some_and(|nbf| nbf > now + skew) {
        return Err(TokenError::NotYetValid);
    }
    let nonce_ok = raw
        .nonce
        .as_deref()
        .is_some_and(|nonce| constant_time_eq(nonce.as_bytes(), expected.nonce.as_bytes()));
    if !nonce_ok {
        return Err(TokenError::Nonce);
    }
    let auth_time = raw
        .auth_time
        .filter(|t| *t > 0 && *t <= now + skew)
        .and_then(|t| DateTime::from_timestamp(t, 0))
        .ok_or(TokenError::AuthTime)?;
    let acr = raw
        .acr
        .as_deref()
        .and_then(Loa::parse)
        .ok_or(TokenError::Acr)?;
    let sid = raw
        .sid
        .filter(|s| is_bounded(s))
        .ok_or(TokenError::Subject)?;
    if !is_bounded(&raw.sub) {
        return Err(TokenError::Subject);
    }
    Ok(IdClaims {
        issuer: raw.iss,
        subject: raw.sub,
        sid,
        auth_time,
        acr,
        email: raw.email.map(Pii::new),
        email_verified: raw.email_verified.unwrap_or(false),
        identity_provider: raw.identity_provider.filter(|alias| !alias.is_empty()),
    })
}

/// `aud` contains our client id; with several audiences `azp` must be ours; `azp`, when
/// present, is always ours (OIDC Core §3.1.3.7 items 3–5).
fn check_audience(aud: &Value, azp: Option<&str>, client_id: &str) -> Result<(), TokenError> {
    let audiences: Vec<&str> = match aud {
        Value::String(one) => vec![one.as_str()],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => return Err(TokenError::Audience),
    };
    if !audiences.contains(&client_id) {
        return Err(TokenError::Audience);
    }
    match azp {
        Some(azp) if azp != client_id => Err(TokenError::Audience),
        None if audiences.len() > 1 => Err(TokenError::Audience),
        _ => Ok(()),
    }
}

/// Matches the `users.kc_subject` / `sessions.kc_sid` column bounds (1–255).
fn is_bounded(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 255
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;

    const ISSUER: &str = "https://auth.example/realms/datropix";
    const NOW: i64 = 1_800_000_000;

    fn valid() -> Map<String, Value> {
        let Value::Object(map) = json!({
            "iss": ISSUER, "aud": "datropix-api", "azp": "datropix-api",
            "exp": NOW + 300, "iat": NOW - 5, "nonce": "n.expected-nonce-value-0000000000",
            "auth_time": NOW - 10, "acr": "loa2", "sub": "kc-sub-1", "sid": "kc-sid-1",
            "email": "person@example.test", "email_verified": true,
        }) else {
            unreachable!()
        };
        map
    }

    fn check(claims: &Map<String, Value>) -> Result<IdClaims, TokenError> {
        let payload = serde_json::to_vec(claims).unwrap();
        check_claims(
            &payload,
            &Expected {
                issuer: ISSUER,
                client_id: "datropix-api",
                nonce: "n.expected-nonce-value-0000000000",
                now: DateTime::from_timestamp(NOW, 0).unwrap(),
            },
        )
    }

    fn with(key: &str, value: Value) -> Map<String, Value> {
        let mut claims = valid();
        claims.insert(key.into(), value);
        claims
    }

    fn without(key: &str) -> Map<String, Value> {
        let mut claims = valid();
        claims.remove(key);
        claims
    }

    #[test]
    fn a_valid_token_keeps_only_the_needed_claims() {
        let claims = check(&valid()).unwrap();
        assert_eq!(claims.subject, "kc-sub-1");
        assert_eq!(claims.sid, "kc-sid-1");
        assert_eq!(claims.acr, Loa::PasswordAndOtp);
        assert_eq!(claims.auth_time.timestamp(), NOW - 10);
        assert!(claims.email_verified);
        assert!(claims.identity_provider.is_none());
        // The e-mail is personal data: never printed.
        assert!(!format!("{claims:?}").contains("person@example.test"));
    }

    #[test]
    fn issuer_must_match_exactly() {
        for iss in [
            "https://auth.example/realms/other",
            "https://auth.example/realms/datropix/",
            "https://evil.example/realms/datropix",
        ] {
            assert_eq!(
                check(&with("iss", json!(iss))).unwrap_err(),
                TokenError::Issuer,
                "{iss}"
            );
        }
    }

    #[test]
    fn audience_rules() {
        assert_eq!(
            check(&with("aud", json!("other"))).unwrap_err(),
            TokenError::Audience
        );
        assert_eq!(
            check(&with("aud", json!(7))).unwrap_err(),
            TokenError::Audience
        );
        assert_eq!(
            check(&with("azp", json!("other"))).unwrap_err(),
            TokenError::Audience
        );
        let mut many = with("aud", json!(["datropix-api", "other"]));
        assert!(check(&many).is_ok());
        many.remove("azp");
        assert_eq!(check(&many).unwrap_err(), TokenError::Audience);
        assert!(check(&without("azp")).is_ok());
    }

    #[test]
    fn time_checks_with_five_minutes_skew() {
        assert_eq!(
            check(&with("exp", json!(NOW - 300))).unwrap_err(),
            TokenError::Expired
        );
        assert!(check(&with("exp", json!(NOW - 299))).is_ok());
        assert_eq!(
            check(&with("iat", json!(NOW + 301))).unwrap_err(),
            TokenError::IssuedInFuture
        );
        assert_eq!(
            check(&with("nbf", json!(NOW + 301))).unwrap_err(),
            TokenError::NotYetValid
        );
        assert!(check(&with("nbf", json!(NOW))).is_ok());
    }

    #[test]
    fn nonce_must_match() {
        assert_eq!(
            check(&with("nonce", json!("n.other"))).unwrap_err(),
            TokenError::Nonce
        );
        assert_eq!(check(&without("nonce")).unwrap_err(), TokenError::Nonce);
    }

    #[test]
    fn auth_time_acr_sub_sid_required() {
        assert_eq!(
            check(&without("auth_time")).unwrap_err(),
            TokenError::AuthTime
        );
        assert_eq!(
            check(&with("auth_time", json!(NOW + 600))).unwrap_err(),
            TokenError::AuthTime
        );
        assert_eq!(check(&without("acr")).unwrap_err(), TokenError::Acr);
        for acr in ["0", "1", "2", "loa3", "LOA2", "gold"] {
            assert_eq!(
                check(&with("acr", json!(acr))).unwrap_err(),
                TokenError::Acr,
                "{acr}"
            );
        }
        assert_eq!(
            check(&with("acr", json!("loa1"))).unwrap().acr,
            Loa::Password
        );
        assert_eq!(check(&without("sid")).unwrap_err(), TokenError::Subject);
        assert_eq!(
            check(&with("sub", json!(""))).unwrap_err(),
            TokenError::Subject
        );
        assert_eq!(
            check(&with("sid", json!("x".repeat(256)))).unwrap_err(),
            TokenError::Subject
        );
    }

    #[test]
    fn email_verified_defaults_to_false() {
        assert!(!check(&without("email_verified")).unwrap().email_verified);
    }
}
