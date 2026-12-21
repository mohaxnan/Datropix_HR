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

/// Which client a signed-in session was opened through (T-0245; `sessions.client_kind`).
///
/// The server sets it at sign-in from the OIDC client the ID token was checked against and stores
/// it with the session; it is never read from a request (header, query or body). `Web` is the kind
/// with fewer rights, so it is also the value of sessions created before the kind existed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClientKind {
    /// The browser app.
    Web,
    /// The phone app (Phase 5).
    MobileApp,
}

impl ClientKind {
    /// The stored code (`WEB` / `MOBILE_APP`).
    pub const fn code(self) -> &'static str {
        match self {
            ClientKind::Web => "WEB",
            ClientKind::MobileApp => "MOBILE_APP",
        }
    }

    /// The kind of a stored code; `None` for anything else.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "WEB" => Some(ClientKind::Web),
            "MOBILE_APP" => Some(ClientKind::MobileApp),
            _ => None,
        }
    }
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
    fn client_kind_codes_round_trip_and_nothing_else_parses() {
        for kind in [ClientKind::Web, ClientKind::MobileApp] {
            assert_eq!(ClientKind::from_code(kind.code()), Some(kind));
        }
        for other in ["", "web", "mobile_app", "MOBILE", "APP", " WEB"] {
            assert_eq!(ClientKind::from_code(other), None, "{other:?}");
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
