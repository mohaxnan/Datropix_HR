//! Who is calling: the [`Authenticated`] extractor and the audit [`RequestMeta`] of a request.
//!
//! The ONLY source of an [`access::Principal`] is the session layer
//! ([`crate::middleware::session`], T-0093): a live session cookie becomes the request's principal.
//! Without one (or without sign-in configured) every endpoint that takes [`Authenticated`] answers
//! 401 UNAUTHENTICATED. A principal is never built from request input (headers, body, query):
//! only server code can insert a request extension.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use kernel::{AppError, ErrorCode, RequestId};

use crate::error::ApiError;

/// The authenticated caller of this request.
#[derive(Debug, Clone, Copy)]
pub struct Authenticated(pub access::Principal);

impl<S: Send + Sync> FromRequestParts<S> for Authenticated {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<access::Principal>()
            .copied()
            .map(Authenticated)
            .ok_or_else(|| {
                AppError::new(ErrorCode::Unauthenticated, "Authentication is required.").into()
            })
    }
}

/// The client the caller's session was opened through (T-0245): `WEB` or `MOBILE_APP`, written by
/// the server at sign-in from the checked OIDC client and read from the session row by the session
/// layer. A header, query or body that claims a kind (e.g. `X-Client-Kind`) is never read. Answers
/// 401 UNAUTHENTICATED without a session, like [`Authenticated`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionClient(pub kernel::ClientKind);

impl<S: Send + Sync> FromRequestParts<S> for SessionClient {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<identity::CurrentSession>()
            .map(|session| SessionClient(session.client_kind))
            .ok_or_else(|| {
                AppError::new(ErrorCode::Unauthenticated, "Authentication is required.").into()
            })
    }
}

/// The request facts stored with an audit event. The request ID is kept when it is a UUID (every
/// server-generated ID is). The client IP is not recorded yet: it needs the trusted-proxy
/// configuration of the deployment (follow-up recorded in card T-0092).
#[derive(Debug, Clone, Copy)]
pub struct Meta(pub audit::RequestMeta);

impl<S: Send + Sync> FromRequestParts<S> for Meta {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let request_id = parts
            .extensions
            .get::<RequestId>()
            .and_then(|id| uuid::Uuid::try_parse(id.as_str()).ok());
        Ok(Meta(audit::RequestMeta {
            request_id,
            ip: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use axum::http::Request;
    use kernel::{ClientKind, TenantId, UserId};

    use super::*;

    fn session(client_kind: ClientKind) -> identity::CurrentSession {
        let now = chrono::Utc::now();
        identity::CurrentSession {
            token_hash: [7; 32],
            csrf_token: "synthetic-csrf".into(),
            user_id: UserId::from_uuid(uuid::Uuid::now_v7()),
            tenant_id: TenantId::from_uuid(uuid::Uuid::now_v7()),
            membership_id: uuid::Uuid::now_v7(),
            expires_at: now,
            idle_expires_at: now,
            client_kind,
            membership_kind: identity::MembershipKind::Member,
        }
    }

    /// Parts of a request that claims to be the phone app in every place a client could write.
    fn claiming_mobile(session: Option<identity::CurrentSession>) -> Parts {
        let (mut parts, ()) = Request::get("/v1/probe?client_kind=MOBILE_APP")
            .header("x-client-kind", "MOBILE_APP")
            .header("x-device-key", "synthetic-device")
            .body(())
            .unwrap()
            .into_parts();
        if let Some(session) = session {
            parts.extensions.insert(session);
        }
        parts
    }

    #[tokio::test]
    async fn the_kind_comes_from_the_session_and_request_claims_change_nothing() {
        for stored in [ClientKind::Web, ClientKind::MobileApp] {
            let mut parts = claiming_mobile(Some(session(stored)));
            let SessionClient(kind) = SessionClient::from_request_parts(&mut parts, &())
                .await
                .unwrap();
            assert_eq!(kind, stored);
        }
    }

    #[tokio::test]
    async fn without_a_session_a_claimed_kind_is_unauthenticated() {
        let mut parts = claiming_mobile(None);
        let rejection = SessionClient::from_request_parts(&mut parts, &())
            .await
            .unwrap_err();
        assert_eq!(rejection.0.code, ErrorCode::Unauthenticated);
    }
}
