//! The one error type for API-facing failures (QUALITY §B "one error format").
//!
//! Wire format (rendered by the api crate, documented in ai-workspace/context/code-structure.md):
//! `{"error": {"code": "NOT_FOUND", "message": "...", "request_id": "...", "details": [...]}}`
//!
//! `code` is a stable English UPPER_SNAKE code the UI translates (ADR-0005 rule 8). `message` is
//! for developers and MUST NOT contain personal data.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// The request is malformed or a field failed validation (see `details`).
    ValidationFailed,
    /// No valid session or credentials.
    Unauthenticated,
    /// Authenticated, but not allowed to do this.
    Forbidden,
    /// The resource does not exist (or is not visible to this tenant/user).
    NotFound,
    /// The HTTP method is not supported on this path.
    MethodNotAllowed,
    /// The request conflicts with the current state (duplicate, stale version).
    Conflict,
    /// The request body is larger than the server accepts.
    PayloadTooLarge,
    /// The request body has the wrong `Content-Type` (JSON endpoints need `application/json`).
    UnsupportedMediaType,
    /// Too many requests; retry later.
    RateLimited,
    /// An unexpected server failure. Details are only in the logs.
    Internal,
    /// A dependency is down or the server is shutting down; retry later.
    ServiceUnavailable,
}

impl ErrorCode {
    pub const fn http_status(self) -> u16 {
        match self {
            ErrorCode::ValidationFailed => 400,
            ErrorCode::Unauthenticated => 401,
            ErrorCode::Forbidden => 403,
            ErrorCode::NotFound => 404,
            ErrorCode::MethodNotAllowed => 405,
            ErrorCode::Conflict => 409,
            ErrorCode::PayloadTooLarge => 413,
            ErrorCode::UnsupportedMediaType => 415,
            ErrorCode::RateLimited => 429,
            ErrorCode::Internal => 500,
            ErrorCode::ServiceUnavailable => 503,
        }
    }
}

/// One field-level problem, e.g. `{"field": "iqama_expiry", "code": "MUST_BE_FUTURE"}`.
/// `field` is a schema field path (never a client-chosen key or value); `code` is UPPER_SNAKE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FieldError {
    pub field: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub details: Vec<FieldError>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        AppError {
            code,
            message: message.into(),
            details: Vec::new(),
        }
    }

    pub fn validation(details: Vec<FieldError>) -> Self {
        AppError {
            code: ErrorCode::ValidationFailed,
            message: "The request has invalid fields.".to_owned(),
            details,
        }
    }

    pub fn not_found() -> Self {
        AppError::new(ErrorCode::NotFound, "The requested resource was not found.")
    }

    pub fn method_not_allowed() -> Self {
        AppError::new(
            ErrorCode::MethodNotAllowed,
            "This method is not allowed on this path.",
        )
    }

    /// Use for unexpected failures. Log the cause separately; the client sees a generic text.
    pub fn internal() -> Self {
        AppError::new(ErrorCode::Internal, "An unexpected error occurred.")
    }

    pub fn is_server_error(&self) -> bool {
        self.code.http_status() >= 500
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialize_as_upper_snake() {
        let cases = [
            (ErrorCode::ValidationFailed, "\"VALIDATION_FAILED\""),
            (ErrorCode::NotFound, "\"NOT_FOUND\""),
            (ErrorCode::ServiceUnavailable, "\"SERVICE_UNAVAILABLE\""),
        ];
        for (code, expected) in cases {
            assert_eq!(serde_json::to_string(&code).unwrap(), expected);
        }
    }

    #[test]
    fn statuses_match_codes() {
        assert_eq!(AppError::not_found().code.http_status(), 404);
        assert_eq!(AppError::validation(vec![]).code.http_status(), 400);
        assert_eq!(ErrorCode::PayloadTooLarge.http_status(), 413);
        assert_eq!(ErrorCode::UnsupportedMediaType.http_status(), 415);
        assert!(AppError::internal().is_server_error());
        assert!(!AppError::not_found().is_server_error());
    }
}
