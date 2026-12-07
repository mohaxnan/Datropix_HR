//! The ONE pagination contract for every list endpoint (ADR-0005 rule 2).
//!
//! Request: query parameters `limit` (1–200, default 50) and `cursor` (opaque string from the
//! previous page's `page.next_cursor`; absent for the first page).
//! Response: `{"items": [...], "page": {"has_more": true, "next_cursor": "..."}}`.
//! `next_cursor` is null exactly when `has_more` is false. Cursors are opaque to clients: their
//! content may change between releases, and clients must never build or parse them.

use serde::Serialize;

use crate::error::{AppError, FieldError};

pub const DEFAULT_PAGE_LIMIT: u32 = 50;
pub const MAX_PAGE_LIMIT: u32 = 200;
/// Longest accepted cursor. Cursors use the URL-safe base64 alphabet (`A-Z a-z 0-9 - _`).
pub const MAX_CURSOR_LEN: usize = 512;

/// The `page` object of every list response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PageInfo {
    /// True if another page exists after this one.
    pub has_more: bool,
    /// Pass as `cursor` to get the next page. Always present; null when `has_more` is false.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_cursor: Option<String>,
}

impl PageInfo {
    /// This is the last page.
    pub fn last() -> Self {
        PageInfo {
            has_more: false,
            next_cursor: None,
        }
    }

    /// More items follow; `next_cursor` fetches them.
    pub fn more(next_cursor: String) -> Self {
        PageInfo {
            has_more: true,
            next_cursor: Some(next_cursor),
        }
    }
}

/// A validated page request, built from the `limit` and `cursor` query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRequest {
    pub limit: u32,
    pub cursor: Option<String>,
}

impl PageRequest {
    /// Validates the raw query values. Errors name the parameter, never echo its value.
    pub fn new(limit: Option<u32>, cursor: Option<String>) -> Result<Self, AppError> {
        let limit = limit.unwrap_or(DEFAULT_PAGE_LIMIT);
        let mut problems = Vec::new();
        if !(1..=MAX_PAGE_LIMIT).contains(&limit) {
            problems.push(field_error("limit", "OUT_OF_RANGE"));
        }
        let cursor = cursor.filter(|c| !c.is_empty());
        if cursor.as_deref().is_some_and(|c| !is_valid_cursor(c)) {
            problems.push(field_error("cursor", "INVALID_VALUE"));
        }
        if problems.is_empty() {
            Ok(PageRequest { limit, cursor })
        } else {
            Err(AppError::validation(problems))
        }
    }
}

fn is_valid_cursor(cursor: &str) -> bool {
    cursor.len() <= MAX_CURSOR_LEN
        && cursor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn field_error(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_bounds() {
        assert_eq!(
            PageRequest::new(None, None).unwrap().limit,
            DEFAULT_PAGE_LIMIT
        );
        assert_eq!(PageRequest::new(Some(1), None).unwrap().limit, 1);
        assert_eq!(PageRequest::new(Some(200), None).unwrap().limit, 200);
        for bad in [0, 201, u32::MAX] {
            let error = PageRequest::new(Some(bad), None).unwrap_err();
            assert_eq!(error.details, vec![field_error("limit", "OUT_OF_RANGE")]);
        }
    }

    #[test]
    fn cursor_is_opaque_but_restricted() {
        let ok = PageRequest::new(None, Some("eyJpZCI6MX0_-".to_owned())).unwrap();
        assert_eq!(ok.cursor.as_deref(), Some("eyJpZCI6MX0_-"));
        assert_eq!(
            PageRequest::new(None, Some(String::new())).unwrap().cursor,
            None
        );
        for bad in [
            "has space",
            "a/b",
            "1000000001=",
            &"a".repeat(MAX_CURSOR_LEN + 1),
        ] {
            let error = PageRequest::new(None, Some(bad.to_owned())).unwrap_err();
            assert_eq!(error.details, vec![field_error("cursor", "INVALID_VALUE")]);
            assert!(!error.message.contains(bad));
        }
    }

    #[test]
    fn page_info_wire_shape() {
        assert_eq!(
            serde_json::to_value(PageInfo::last()).unwrap(),
            serde_json::json!({"has_more": false, "next_cursor": null})
        );
        assert_eq!(
            serde_json::to_value(PageInfo::more("abc".to_owned())).unwrap(),
            serde_json::json!({"has_more": true, "next_cursor": "abc"})
        );
    }
}
