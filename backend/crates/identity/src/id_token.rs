//! ID-token checks (ADR-0017 D2.3) on top of the `openidconnect` verifier. Every check has a
//! negative test (KC-1).
//!
//! The library checks: signature with the realm JWKS, `alg` allow-list (asymmetric only — RS256,
//! PS256, ES256; `none` and HMAC refused), no `crit`, `iss` exact, `aud` contains our client id and
//! no other audience, `exp`, `nonce`. Our hooks add: the 5-minute skew, `iat` not in the future,
//! `auth_time` present, `acr` a pinned level; and after it: `azp`, `nbf`, `sub` / `sid` bounds.
//!
//! Only the claims we need survive (D2.2): `sub`, `sid`, `auth_time`, `acr`, `email`,
//! `email_verified`, `identity_provider`. The token itself is dropped after this.

use chrono::{DateTime, TimeDelta, Utc};
use kernel::Pii;
use openidconnect::core::{CoreJsonWebKeySet, CoreJwsSigningAlgorithm};
use openidconnect::{
    ClaimsVerificationError, ClientId, IdTokenVerifier, IssuerUrl, Nonce,
    SignatureVerificationError,
};

use crate::keycloak::{Keycloak, KeycloakError, KeycloakIdToken};

/// Clock skew allowed on `exp` / `iat` / `nbf` / `auth_time` (D2.3: at most 5 min).
pub const MAX_SKEW: TimeDelta = TimeDelta::minutes(5);

/// What a login reached (realm `acr.loa.map` = `{"loa1":1,"loa2":2,"loa2-required":3}`, realm
/// baseline T-0104 + T-0139; KC-2 asserts the strings). `loa1` = password only; `loa2` = the
/// user's own second factor ran in this authentication; `loa2-required` = second factor
/// mandatory (Keycloak enrols a user who has none). Both `loa2` values are MFA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loa {
    Password,
    PasswordAndOtp,
}

impl Loa {
    /// The `acr_values` a round trip asks for when the company needs `self` (T-0139).
    ///
    /// A company without MFA still asks for `loa2`: Keycloak reaches it only when the user's own
    /// OTP / recovery code ran in this authentication and never enrols for it, so a password-only
    /// user comes back with `loa1` and a user with OTP is asked once and comes back with `loa2`
    /// (no second round trip). A company with MFA asks for `loa2-required`, the only level at
    /// which Keycloak makes a user without OTP enrol.
    pub fn requested_acr(self) -> &'static str {
        match self {
            Loa::Password => "loa2",
            Loa::PasswordAndOtp => "loa2-required",
        }
    }

    fn parse(acr: &str) -> Option<Self> {
        match acr {
            "loa1" => Some(Loa::Password),
            "loa2" | "loa2-required" => Some(Loa::PasswordAndOtp),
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

/// Why an ID token was refused. Never carries token content (the library's messages quote
/// claims, so they are dropped here).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("not a compact JWS of the expected shape")]
    Malformed,
    #[error("algorithm not allowed")]
    AlgorithmNotAllowed,
    #[error("unknown key id")]
    UnknownKey,
    #[error("bad signature")]
    BadSignature,
    #[error("keycloak: {0}")]
    Keycloak(#[from] KeycloakError),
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

/// What the claims must equal.
pub struct Expected<'a> {
    pub issuer: &'a IssuerUrl,
    pub client_id: &'a str,
    pub nonce: &'a str,
    pub now: DateTime<Utc>,
}

/// Verifies `token` against the cached realm keys; an unknown key refetches the JWKS (rate
/// limited, [`crate::keycloak::JWKS_REFRESH_INTERVAL`]) and verifies once more.
pub async fn validate(
    keycloak: &Keycloak,
    token: &KeycloakIdToken,
    expected: &Expected<'_>,
) -> Result<IdClaims, TokenError> {
    match verify(token, keycloak.cached_keys(), expected) {
        Err(TokenError::UnknownKey) => match keycloak.refresh_keys().await? {
            Some(keys) => verify(token, keys, expected),
            None => Err(TokenError::UnknownKey),
        },
        other => other,
    }
}

const IAT_IN_FUTURE: &str = "iat in the future";

/// Every D2.3 check of `token` with `keys`.
pub fn verify(
    token: &KeycloakIdToken,
    keys: CoreJsonWebKeySet,
    expected: &Expected<'_>,
) -> Result<IdClaims, TokenError> {
    let now = expected.now;
    let latest = now + MAX_SKEW;
    let verifier = IdTokenVerifier::new_public_client(
        ClientId::new(expected.client_id.to_owned()),
        expected.issuer.clone(),
        keys,
    )
    .set_allowed_algs([
        CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
        CoreJwsSigningAlgorithm::RsaSsaPssSha256,
        CoreJwsSigningAlgorithm::EcdsaP256Sha256,
    ])
    // `exp` is compared with this time: the skew is allowed on it.
    .set_time_fn(move || now - MAX_SKEW)
    .set_issue_time_verifier_fn(move |iat| {
        if iat > latest {
            Err(IAT_IN_FUTURE.to_owned())
        } else {
            Ok(())
        }
    })
    .set_auth_time_verifier_fn(move |auth_time| match auth_time {
        Some(t) if t.timestamp() > 0 && t <= latest => Ok(()),
        _ => Err(String::new()),
    })
    .set_auth_context_verifier_fn(|acr| match acr.and_then(|a| Loa::parse(a.as_str())) {
        Some(_) => Ok(()),
        None => Err(String::new()),
    });
    let nonce = Nonce::new(expected.nonce.to_owned());
    let claims = token.claims(&verifier, &nonce).map_err(refusal)?;

    // OIDC Core §3.1.3.7 items 4–5 (the library leaves `azp` to the client).
    match claims.authorized_party() {
        Some(azp) if azp.as_str() != expected.client_id => return Err(TokenError::Audience),
        None if claims.audiences().len() > 1 => return Err(TokenError::Audience),
        _ => {}
    }
    let extra = claims.additional_claims();
    if extra.nbf.is_some_and(|nbf| nbf > latest.timestamp()) {
        return Err(TokenError::NotYetValid);
    }
    let subject = claims.subject().as_str();
    let sid = extra
        .sid
        .clone()
        .filter(|s| is_bounded(s))
        .ok_or(TokenError::Subject)?;
    if !is_bounded(subject) {
        return Err(TokenError::Subject);
    }
    Ok(IdClaims {
        issuer: claims.issuer().as_str().to_owned(),
        subject: subject.to_owned(),
        sid,
        auth_time: claims.auth_time().ok_or(TokenError::AuthTime)?,
        acr: claims
            .auth_context_ref()
            .and_then(|acr| Loa::parse(acr.as_str()))
            .ok_or(TokenError::Acr)?,
        email: claims
            .email()
            .map(|email| Pii::new(email.as_str().to_owned())),
        email_verified: claims.email_verified().unwrap_or(false),
        identity_provider: extra
            .identity_provider
            .clone()
            .filter(|alias| !alias.is_empty()),
    })
}

/// The library error as a kind (its message may quote claims: never kept).
fn refusal(error: ClaimsVerificationError) -> TokenError {
    match error {
        ClaimsVerificationError::InvalidIssuer(_) => TokenError::Issuer,
        ClaimsVerificationError::InvalidAudience(_) => TokenError::Audience,
        ClaimsVerificationError::Expired(message) if message == IAT_IN_FUTURE => {
            TokenError::IssuedInFuture
        }
        ClaimsVerificationError::Expired(_) => TokenError::Expired,
        ClaimsVerificationError::InvalidNonce(_) => TokenError::Nonce,
        ClaimsVerificationError::InvalidAuthTime(_) => TokenError::AuthTime,
        ClaimsVerificationError::InvalidAuthContext(_) => TokenError::Acr,
        ClaimsVerificationError::SignatureVerification(error) => match error {
            SignatureVerificationError::NoMatchingKey => TokenError::UnknownKey,
            // `alg: none` is reported as "no signature".
            SignatureVerificationError::DisallowedAlg(_)
            | SignatureVerificationError::UnsupportedAlg(_)
            | SignatureVerificationError::NoSignature => TokenError::AlgorithmNotAllowed,
            _ => TokenError::BadSignature,
        },
        _ => TokenError::Malformed,
    }
}

/// Matches the `users.kc_subject` / `sessions.kc_sid` column bounds (1–255).
fn is_bounded(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 255
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::testing::SigningKey;

    const ISSUER: &str = "https://auth.example/realms/datropix";
    const NOW: i64 = 1_800_000_000;
    const NONCE: &str = "n.expected-nonce-value-0000000000";

    fn valid() -> Map<String, Value> {
        let Value::Object(map) = json!({
            "iss": ISSUER, "aud": "datropix-api", "azp": "datropix-api",
            "exp": NOW + 300, "iat": NOW - 5, "nonce": NONCE,
            "auth_time": NOW - 10, "acr": "loa2", "sub": "kc-sub-1", "sid": "kc-sid-1",
            "email": "person@example.test", "email_verified": true,
        }) else {
            unreachable!()
        };
        map
    }

    fn keys(key: &SigningKey) -> CoreJsonWebKeySet {
        serde_json::from_value(json!({ "keys": [key.jwk()] })).unwrap()
    }

    fn verify_signed(key: &SigningKey, token: &str) -> Result<IdClaims, TokenError> {
        let issuer = IssuerUrl::new(ISSUER.into()).unwrap();
        let token: KeycloakIdToken = token.parse().map_err(|_| TokenError::Malformed)?;
        verify(
            &token,
            keys(key),
            &Expected {
                issuer: &issuer,
                client_id: "datropix-api",
                nonce: NONCE,
                now: DateTime::from_timestamp(NOW, 0).unwrap(),
            },
        )
    }

    fn check(claims: &Map<String, Value>) -> Result<IdClaims, TokenError> {
        let key = SigningKey::generate("k1");
        verify_signed(&key, &key.sign(&Value::Object(claims.clone())))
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
    fn signature_tampering_and_foreign_keys_fail() {
        let key = SigningKey::generate("k1");
        let token = key.sign(&Value::Object(valid()));
        // Payload swapped, signature kept.
        let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
        let other = key.sign(&Value::Object(with("sub", json!("kc-sub-2"))));
        parts[1] = other.split('.').nth(1).unwrap().to_owned();
        assert_eq!(
            verify_signed(&key, &parts.join(".")).unwrap_err(),
            TokenError::BadSignature
        );
        // Another key with the same kid.
        let impostor = SigningKey::generate("k1");
        assert_eq!(
            verify_signed(&impostor, &token).unwrap_err(),
            TokenError::BadSignature
        );
        // A kid the realm does not publish.
        let unknown = SigningKey::generate("k2");
        assert_eq!(
            verify_signed(&key, &unknown.sign(&Value::Object(valid()))).unwrap_err(),
            TokenError::UnknownKey
        );
    }

    #[test]
    fn alg_allow_list_and_header_rules() {
        let key = SigningKey::generate("k1");
        let claims = Value::Object(valid());
        for alg in ["none", "HS256", "HS512", "RS384", "ES384", "EdDSA"] {
            let token = key.sign_with_header(&json!({"alg": alg, "kid": "k1"}), &claims);
            let error = verify_signed(&key, &token).unwrap_err();
            assert!(
                matches!(
                    error,
                    TokenError::AlgorithmNotAllowed | TokenError::Malformed
                ),
                "{alg}: {error:?}"
            );
        }
        let crit = key.sign_with_header(
            &json!({"alg": "ES256", "kid": "k1", "crit": ["b64"]}),
            &claims,
        );
        assert_eq!(
            verify_signed(&key, &crit).unwrap_err(),
            TokenError::Malformed
        );
        for bad in ["", "a.b", "a.b.c.d", "!!.e30.AA"] {
            assert_eq!(
                verify_signed(&key, bad).unwrap_err(),
                TokenError::Malformed,
                "{bad}"
            );
        }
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
            check(&with("azp", json!("other"))).unwrap_err(),
            TokenError::Audience
        );
        // Another audience beside ours is not trusted (OIDC Core §3.1.3.7 item 3).
        assert_eq!(
            check(&with("aud", json!(["datropix-api", "other"]))).unwrap_err(),
            TokenError::Audience
        );
        assert!(check(&with("aud", json!(["datropix-api"]))).is_ok());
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
        for acr in [
            "0",
            "1",
            "2",
            "3",
            "loa3",
            "LOA2",
            "gold",
            "loa2-REQUIRED",
            "loa2 loa2-required",
            "loa1-required",
        ] {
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
        // T-0139: both second-factor levels of the realm are MFA.
        for acr in ["loa2", "loa2-required"] {
            assert_eq!(
                check(&with("acr", json!(acr))).unwrap().acr,
                Loa::PasswordAndOtp,
                "{acr}"
            );
        }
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
    fn requested_acr_never_asks_loa1_alone() {
        // T-0139: a login always asks at least for `loa2`, so a user with OTP reaches it in the
        // same authentication that asked the code; only an MFA company asks the enrolling level.
        assert_eq!(Loa::Password.requested_acr(), "loa2");
        assert_eq!(Loa::PasswordAndOtp.requested_acr(), "loa2-required");
        for loa in [Loa::Password, Loa::PasswordAndOtp] {
            assert!(Loa::parse(loa.requested_acr()).is_some_and(Loa::is_mfa));
        }
    }

    #[test]
    fn email_verified_defaults_to_false() {
        assert!(!check(&without("email_verified")).unwrap().email_verified);
    }
}
