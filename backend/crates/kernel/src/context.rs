//! Per-request context passed explicitly to services.

use std::fmt;

use crate::ids::{TenantId, UserId};

/// Maximum accepted length of a client-supplied request ID.
pub const REQUEST_ID_MAX_LEN: usize = 64;

/// Correlates every log line, error body and response header of one request.
///
/// A client may send its own `x-request-id`; it is accepted only if it is 1–64 characters of
/// `[A-Za-z0-9._-]` (so it can never inject text into logs). Otherwise a new UUIDv7 is used.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(String);

impl RequestId {
    pub fn generate() -> Self {
        RequestId(uuid::Uuid::now_v7().to_string())
    }

    /// Returns `None` if `value` is not a safe request ID.
    pub fn parse(value: &str) -> Option<Self> {
        let valid_len = !value.is_empty() && value.len() <= REQUEST_ID_MAX_LEN;
        let valid_chars = value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        (valid_len && valid_chars).then(|| RequestId(value.to_owned()))
    }

    /// Uses the client value when it is safe, otherwise generates a new one.
    pub fn from_client_or_generate(value: Option<&str>) -> Self {
        value.and_then(Self::parse).unwrap_or_else(Self::generate)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The tenant a request acts for. Set by authentication (Phase 2) and used by the db crate to
/// set `app.tenant_id` on every transaction (ADR-0002).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TenantContext {
    pub tenant_id: TenantId,
}

/// Everything a service needs to know about who is calling. `tenant` and `user` stay `None`
/// until authentication exists (Phase 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestContext {
    pub request_id: RequestId,
    pub tenant: Option<TenantContext>,
    pub user_id: Option<UserId>,
}

impl RequestContext {
    pub fn anonymous(request_id: RequestId) -> Self {
        RequestContext {
            request_id,
            tenant: None,
            user_id: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_safe_client_ids() {
        for value in ["abc", "a1-b2_c3.d4", &"x".repeat(REQUEST_ID_MAX_LEN)] {
            assert_eq!(RequestId::parse(value).unwrap().as_str(), value);
        }
    }

    #[test]
    fn rejects_unsafe_client_ids() {
        let too_long = "x".repeat(REQUEST_ID_MAX_LEN + 1);
        for value in [
            "",
            "has space",
            "line\nbreak",
            "quote\"",
            "عربي",
            too_long.as_str(),
        ] {
            assert!(RequestId::parse(value).is_none(), "should reject {value:?}");
        }
    }

    #[test]
    fn falls_back_to_generated_id() {
        let generated = RequestId::from_client_or_generate(Some("bad value"));
        assert_ne!(generated.as_str(), "bad value");
        assert!(uuid::Uuid::parse_str(generated.as_str()).is_ok());
        assert_eq!(
            RequestId::from_client_or_generate(Some("ok-1")).as_str(),
            "ok-1"
        );
    }
}
