//! Who is calling: the [`Authenticated`] extractor and the audit [`RequestMeta`] of a request.
//!
//! Until identity (T-0093) adds the session middleware, NOTHING puts an [`access::Principal`] into
//! the request, so every endpoint that takes [`Authenticated`] answers 401 UNAUTHENTICATED: the
//! endpoints exist and are documented, but cannot be used. A principal is never built from
//! request input (headers, body, query): only server code can insert a request extension.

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
