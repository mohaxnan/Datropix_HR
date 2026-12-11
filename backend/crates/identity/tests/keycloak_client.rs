//! The Keycloak client against the fake realm over real HTTP: JWKS refresh rate limit (D2.3,
//! KC-1), ID-token signature checks end to end, Admin API session delete with a cached admin
//! token (D2.10). Synthetic values only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use chrono::Utc;
use identity::id_token::{self, Expected, IdClaims, TokenError};
use identity::keycloak::Keycloak;
use identity::testing::{FakeKeycloak, SigningKey};
use serde_json::json;

fn claims(kc: &FakeKeycloak, nonce: &str) -> serde_json::Value {
    let now = Utc::now().timestamp();
    json!({
        "iss": kc.issuer.as_str(), "aud": "datropix-api", "exp": now + 300, "iat": now,
        "nonce": nonce, "auth_time": now, "acr": "loa1", "sub": "s", "sid": "x",
    })
}

async fn validate(client: &Keycloak, token: &str) -> Result<IdClaims, TokenError> {
    let token = token.parse().map_err(|_| TokenError::Malformed)?;
    let expected = Expected {
        issuer: client.issuer(),
        client_id: "datropix-api",
        nonce: "n.1",
        now: Utc::now(),
    };
    id_token::validate(client, &token, &expected).await
}

#[tokio::test]
async fn id_token_signed_by_the_realm_key_is_accepted() {
    let kc = FakeKeycloak::start().await;
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    let token = kc.key().sign(&claims(&kc, "n.1"));
    let accepted = validate(&client, &token).await.unwrap();
    assert_eq!(accepted.subject, "s");
    // The issuer from the config has no trailing slash, like Keycloak's `iss`.
    assert!(!kc.issuer.as_str().ends_with('/'));
}

#[tokio::test]
async fn unknown_kid_refreshes_the_jwks_at_most_once_per_minute() {
    let kc = FakeKeycloak::start().await;
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    let forger = SigningKey::generate("not-published");
    for _ in 0..5 {
        let token = forger.sign(&claims(&kc, "n.1"));
        let error = validate(&client, &token).await.unwrap_err();
        assert_eq!(error, TokenError::UnknownKey);
    }
    assert_eq!(kc.jwks_fetches(), 1, "forged kids must not hammer Keycloak");

    // A known kid is served from the cache.
    let token = kc.key().sign(&claims(&kc, "n.1"));
    assert!(validate(&client, &token).await.is_ok());
    assert_eq!(kc.jwks_fetches(), 1);
}

#[tokio::test]
async fn forged_signature_with_the_published_kid_is_refused() {
    let kc = FakeKeycloak::start().await;
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    // Load the real key first, so the forgery meets it (not an unknown-key miss).
    assert!(
        validate(&client, &kc.key().sign(&claims(&kc, "n.1")))
            .await
            .is_ok()
    );
    let forger = SigningKey::generate(kc.key().kid());
    let token = forger.sign(&claims(&kc, "n.1"));
    assert_eq!(
        validate(&client, &token).await.unwrap_err(),
        TokenError::BadSignature
    );
    // `alg: none` and HMAC never reach a key.
    for alg in ["none", "HS256"] {
        let token = kc.key().sign_with_header(
            &json!({"alg": alg, "kid": kc.key().kid()}),
            &claims(&kc, "n.1"),
        );
        let error = validate(&client, &token).await.unwrap_err();
        assert!(
            matches!(
                error,
                TokenError::AlgorithmNotAllowed | TokenError::Malformed
            ),
            "{alg}: {error:?}"
        );
    }
}

#[tokio::test]
async fn admin_session_delete_reuses_one_admin_token() {
    let kc = FakeKeycloak::start().await;
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    client.delete_user_session("sid-1").await.unwrap();
    client.delete_user_session("sid/../2").await.unwrap();
    // The sid is one encoded path segment: it can never reach another Admin API path.
    assert_eq!(kc.deleted_sessions(), vec!["sid-1", "sid/../2"]);
    assert_eq!(kc.admin_tokens_issued(), 1);
}

#[tokio::test]
async fn wrong_client_secret_is_an_error_not_a_session_delete() {
    let kc = FakeKeycloak::start().await;
    let mut config = kc.config();
    config.provisioning_client.client_secret = identity::Secret::new("wrong");
    let client = Keycloak::new(Arc::new(config)).unwrap();
    assert!(client.delete_user_session("sid-1").await.is_err());
    assert!(kc.deleted_sessions().is_empty());
}
