//! Request extractors that reject in the ONE error format (review T-0008 #1).
//!
//! Handlers MUST use `ApiJson`, `ApiPath` and `ApiQuery` instead of axum's `Json` / `Path` /
//! `Query` extractors (clippy `disallowed-types` enforces Path/Query). axum's own rejections
//! answer in plain text and echo the offending input; these wrappers answer with
//! `{"error": {...}}`, a generic message, and `details` that name a schema field and a code,
//! NEVER the received value or a client-chosen key.
#![allow(clippy::disallowed_types)] // The only place allowed to wrap axum's Path/Query.

use std::error::Error as StdError;

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use kernel::{AppError, ErrorCode, FieldError};
use serde::de::DeserializeOwned;

use crate::error::ApiError;

/// JSON request body. Requires `Content-Type: application/json`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApiJson<T>(pub T);

/// Path parameters, e.g. `ApiPath<EmployeeParams>` for `/v1/people/employees/{employee_id}`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApiPath<T>(pub T);

/// Query-string parameters.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApiQuery<T>(pub T);

impl<T, S> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(request, state).await {
            Ok(axum::Json(value)) => Ok(ApiJson(value)),
            Err(rejection) => Err(json_rejection(&rejection).into()),
        }
    }
}

impl<T, S> FromRequestParts<S> for ApiPath<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(ApiPath(value)),
            Err(rejection) => Err(path_rejection(&rejection).into()),
        }
    }
}

impl<T, S> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(value)) => Ok(ApiQuery(value)),
            Err(rejection) => Err(query_rejection(&rejection).into()),
        }
    }
}

const INVALID_VALUE: &str = "INVALID_VALUE";

fn json_rejection(rejection: &JsonRejection) -> AppError {
    match rejection {
        JsonRejection::JsonDataError(error) => invalid(
            "The request body has invalid fields.",
            vec![json_data_detail(error)],
        ),
        JsonRejection::JsonSyntaxError(_) => invalid(
            "The request body is not valid JSON.",
            vec![detail("body", "INVALID_JSON")],
        ),
        JsonRejection::MissingJsonContentType(_) => AppError::new(
            ErrorCode::UnsupportedMediaType,
            "The request must have Content-Type: application/json.",
        ),
        other => by_status(other.status(), "The request body could not be read."),
    }
}

fn path_rejection(rejection: &PathRejection) -> AppError {
    match rejection {
        PathRejection::FailedToDeserializePathParams(error) if error.status().is_client_error() => {
            let field = path_key(error.kind()).unwrap_or("path");
            invalid(
                "The request path has invalid parameters.",
                vec![detail(field, INVALID_VALUE)],
            )
        }
        other => by_status(other.status(), "The request path has invalid parameters."),
    }
}

fn query_rejection(rejection: &QueryRejection) -> AppError {
    let message = innermost_message(rejection);
    let field_error = match quoted_after(&message, "missing field `") {
        Some(name) => detail(name, "MISSING_FIELD"),
        None => detail("query", INVALID_VALUE),
    };
    invalid(
        "The query string has invalid parameters.",
        vec![field_error],
    )
}

/// Maps a rejection with no dedicated handling by its HTTP status. Server-side statuses are
/// programming errors (e.g. a route/extractor mismatch) and become INTERNAL.
fn by_status(status: StatusCode, message: &str) -> AppError {
    match status {
        StatusCode::PAYLOAD_TOO_LARGE => {
            AppError::new(ErrorCode::PayloadTooLarge, "The request body is too large.")
        }
        StatusCode::UNSUPPORTED_MEDIA_TYPE => AppError::new(
            ErrorCode::UnsupportedMediaType,
            "The request has an unsupported Content-Type.",
        ),
        status if status.is_server_error() => {
            tracing::error!(
                status = status.as_u16(),
                "extractor failed with a server-side rejection"
            );
            AppError::internal()
        }
        _ => invalid(message, Vec::new()),
    }
}

/// The field for a JSON data error: the schema path of the bad value, or the name of a missing
/// field. Unknown keys are reported on their parent and never named (the key is client input).
fn json_data_detail(error: &(dyn StdError + 'static)) -> FieldError {
    let located = find_source::<serde_path_to_error::Error<serde_json::Error>>(error);
    let message = located.map_or_else(|| innermost_message(error), |l| l.inner().to_string());
    let path = located
        .map(|l| l.path().to_string())
        .filter(|path| path != ".");

    if let Some(name) = quoted_after(&message, "missing field `") {
        // For a missing field the path points at the parent object.
        let field = match path.as_deref().filter(|p| is_safe_field_path(p)) {
            Some(parent) => format!("{parent}.{name}"),
            None => name.to_owned(),
        };
        return detail(&field, "MISSING_FIELD");
    }
    if message.starts_with("unknown field") {
        // The path ENDS with the client's unknown key: report the parent only.
        let parent = path
            .as_deref()
            .and_then(|p| p.rsplit_once('.'))
            .map(|(parent, _)| parent)
            .filter(|p| is_safe_field_path(p));
        return detail(parent.unwrap_or("body"), "UNKNOWN_FIELD");
    }
    let field = path.as_deref().filter(|p| is_safe_field_path(p));
    detail(field.unwrap_or("body"), INVALID_VALUE)
}

/// The route parameter name, which comes from our route definition, not from the client.
fn path_key(kind: &axum::extract::path::ErrorKind) -> Option<&str> {
    use axum::extract::path::ErrorKind;
    let key = match kind {
        ErrorKind::ParseErrorAtKey { key, .. }
        | ErrorKind::DeserializeError { key, .. }
        | ErrorKind::InvalidUtf8InPathParam { key } => key.as_str(),
        _ => return None,
    };
    is_safe_field_path(key).then_some(key)
}

/// The text between `prefix` and the next backtick, if it is a safe snake_case identifier.
/// Used for "missing field `x`", where `x` is a field of OUR type, not client input.
fn quoted_after<'a>(message: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = message.strip_prefix(prefix)?;
    let name = rest.split('`').next()?;
    is_safe_field_path(name).then_some(name)
}

/// Schema field paths look like `items[0].unit_price`: dot-separated snake_case names that start
/// with a lowercase letter, each optionally followed by `[index]`. Anything else could be
/// client-chosen text (e.g. a map key) and is never echoed.
fn is_safe_field_path(path: &str) -> bool {
    !path.is_empty() && path.len() <= 128 && path.split('.').all(is_safe_segment)
}

fn is_safe_segment(segment: &str) -> bool {
    let name = segment.split('[').next().unwrap_or_default();
    let indices = &segment[name.len()..];
    let name_ok = name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let indices_ok = indices.split_terminator(']').all(|index| {
        index
            .strip_prefix('[')
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
    });
    name_ok && indices_ok
}

fn innermost_message(error: &(dyn StdError + 'static)) -> String {
    let mut current = error;
    while let Some(next) = current.source() {
        current = next;
    }
    current.to_string()
}

fn find_source<'a, T: StdError + 'static>(error: &'a (dyn StdError + 'static)) -> Option<&'a T> {
    let mut current = Some(error);
    while let Some(error) = current {
        if let Some(found) = error.downcast_ref::<T>() {
            return Some(found);
        }
        current = error.source();
    }
    None
}

fn invalid(message: &str, details: Vec<FieldError>) -> AppError {
    AppError {
        code: ErrorCode::ValidationFailed,
        message: message.to_owned(),
        details,
    }
}

fn detail(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_field_paths() {
        for ok in [
            "n",
            "unit_price",
            "items[0].unit_price",
            "a.b2.c_d",
            "lines[10][2].x",
        ] {
            assert!(is_safe_field_path(ok), "should accept {ok}");
        }
        let too_long = "a".repeat(129);
        for bad in [
            "",
            "1000000001",
            "Name",
            "a..b",
            ".a",
            "a.",
            "a[]",
            "a[x]",
            "a]",
            "a b",
            "عربي",
            "_hidden",
            "a.1000000001",
            too_long.as_str(),
        ] {
            assert!(!is_safe_field_path(bad), "should reject {bad:?}");
        }
    }

    #[test]
    fn quoted_after_only_returns_safe_names() {
        assert_eq!(
            quoted_after("missing field `name`", "missing field `"),
            Some("name")
        );
        assert_eq!(
            quoted_after("missing field `Bad Key`", "missing field `"),
            None
        );
        assert_eq!(quoted_after("other text", "missing field `"), None);
    }
}
