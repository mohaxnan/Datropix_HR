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

// T-0093 part 3: the provisioning client of invites (ADR-0017 D4.5, D4.6).

#[tokio::test]
async fn a_new_invitee_gets_an_account_with_the_three_actions() {
    let kc = FakeKeycloak::start().await;
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    let invitee = client.invitee("new.person@example.test").await.unwrap();
    assert_eq!(
        invitee.actions,
        vec![
            identity::keycloak::VERIFY_EMAIL,
            identity::keycloak::UPDATE_PASSWORD,
            identity::keycloak::CONFIGURE_TOTP
        ]
    );
    let accounts = kc.accounts();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, invitee.user_id);
    assert_eq!(accounts[0].email, "new.person@example.test");
    assert_eq!(
        accounts[0].required_actions,
        vec!["VERIFY_EMAIL", "UPDATE_PASSWORD", "CONFIGURE_TOTP"]
    );
    // A second invite finds the same account (no second create) with its actions still pending.
    let again = client.invitee("new.person@example.test").await.unwrap();
    assert_eq!(again, invitee);
    assert_eq!(kc.accounts().len(), 1);
    // One admin token for all calls.
    assert_eq!(kc.admin_tokens_issued(), 1);
}

#[tokio::test]
async fn an_existing_account_is_only_asked_to_prove_the_mailbox() {
    let kc = FakeKeycloak::start().await;
    kc.add_account("kc-existing", "existing@example.test");
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    let invitee = client.invitee("existing@example.test").await.unwrap();
    assert_eq!(invitee.user_id, "kc-existing");
    assert_eq!(invitee.actions, vec![identity::keycloak::VERIFY_EMAIL]);
    assert_eq!(
        kc.accounts().len(),
        1,
        "no account created, no credential touched"
    );
}

#[tokio::test]
async fn the_actions_email_carries_the_link_lifespan_and_invite_client() {
    let kc = FakeKeycloak::start().await;
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    let invitee = client.invitee("p@example.test").await.unwrap();
    let redirect = url::Url::parse("http://127.0.0.1:5173/invite/accept?token=abc").unwrap();
    client
        .send_actions_email(
            &invitee.user_id,
            &invitee.actions,
            &redirect,
            std::time::Duration::from_secs(172_800),
        )
        .await
        .unwrap();
    let emails = kc.actions_emails();
    assert_eq!(emails.len(), 1);
    assert_eq!(emails[0].user_id, invitee.user_id);
    assert_eq!(emails[0].client_id, "datropix-invite");
    assert_eq!(emails[0].redirect_uri, redirect.as_str());
    assert_eq!(emails[0].invite_token(), "abc");
    assert_eq!(emails[0].lifespan, 172_800);
    assert_eq!(
        emails[0].actions,
        vec!["VERIFY_EMAIL", "UPDATE_PASSWORD", "CONFIGURE_TOTP"]
    );
    // An unknown account is an error, never a silent success.
    let error = client
        .send_actions_email(
            "kc-missing",
            &["VERIFY_EMAIL"],
            &redirect,
            std::time::Duration::from_secs(60),
        )
        .await
        .unwrap_err();
    assert_eq!(error, identity::keycloak::KeycloakError::Status(404));
}

/// Issue 2026-12-26_T-0093-invite-client-id-backend: the invite page is a redirect URI of the invite
/// client only; sending the login client id (exact redirects, ADR-0017 D2.1) is refused like a real
/// realm refuses it.
#[tokio::test]
async fn an_actions_email_named_for_the_login_client_is_refused() {
    let kc = FakeKeycloak::start().await;
    let mut config = kc.config();
    config.invite_client_id = identity::testing::LOGIN_CLIENT.into();
    let client = Keycloak::new(Arc::new(config)).unwrap();
    let invitee = client.invitee("p@example.test").await.unwrap();
    let redirect = url::Url::parse("http://127.0.0.1:5173/invite/accept?token=abc").unwrap();
    let error = client
        .send_actions_email(
            &invitee.user_id,
            &invitee.actions,
            &redirect,
            std::time::Duration::from_secs(60),
        )
        .await
        .unwrap_err();
    assert_eq!(error, identity::keycloak::KeycloakError::Status(400));
    assert!(kc.actions_emails().is_empty());
}

#[tokio::test]
async fn a_failing_users_api_is_an_error() {
    let kc = FakeKeycloak::start().await;
    kc.fail_users_api(Some(503));
    let client = Keycloak::new(Arc::new(kc.config())).unwrap();
    let error = client.invitee("p@example.test").await.unwrap_err();
    assert_eq!(error, identity::keycloak::KeycloakError::Status(503));
    assert!(kc.accounts().is_empty());
}
