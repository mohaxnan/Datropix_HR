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
///
/// Invariant (T-0031): `next_cursor` is `Some(valid cursor)` exactly when `has_more` is true.
/// The fields are private so the only ways to build one are [`PageInfo::last`] and
/// [`PageInfo::more`], which checks the cursor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PageInfo {
    /// True if another page exists after this one.
    has_more: bool,
    /// Pass as `cursor` to get the next page. Always present; null when `has_more` is false.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    next_cursor: Option<String>,
}

/// A server-built cursor that clients could not send back (empty, too long or not URL-safe).
/// This is a programming error in the list query, never a client error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("next_cursor must be 1 to {MAX_CURSOR_LEN} URL-safe base64 characters")]
pub struct InvalidCursor;

impl PageInfo {
    /// This is the last page.
    pub fn last() -> Self {
        PageInfo {
            has_more: false,
            next_cursor: None,
        }
    }

    /// More items follow; `next_cursor` fetches them. Rejects a cursor that [`PageRequest::new`]
    /// would refuse when the client sends it back (including the empty string).
    pub fn more(next_cursor: String) -> Result<Self, InvalidCursor> {
        if next_cursor.is_empty() || !is_valid_cursor(&next_cursor) {
            return Err(InvalidCursor);
        }
        Ok(PageInfo {
            has_more: true,
            next_cursor: Some(next_cursor),
        })
    }

    pub const fn has_more(&self) -> bool {
        self.has_more
    }

    pub fn next_cursor(&self) -> Option<&str> {
        self.next_cursor.as_deref()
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
            serde_json::to_value(PageInfo::more("abc".to_owned()).unwrap()).unwrap(),
            serde_json::json!({"has_more": true, "next_cursor": "abc"})
        );
    }

    #[test]
    fn page_info_never_has_more_without_a_usable_cursor() {
        for bad in [
            String::new(),
            "a b".to_owned(),
            "a".repeat(MAX_CURSOR_LEN + 1),
        ] {
            assert_eq!(PageInfo::more(bad), Err(InvalidCursor));
        }
        let page = PageInfo::more("eyJpZCI6MX0_-".to_owned()).unwrap();
        assert!(page.has_more());
        assert_eq!(page.next_cursor(), Some("eyJpZCI6MX0_-"));
        // Every cursor the server can hand out is accepted when the client sends it back.
        let echoed = PageRequest::new(None, page.next_cursor().map(str::to_owned)).unwrap();
        assert_eq!(echoed.cursor.as_deref(), page.next_cursor());
        let last = PageInfo::last();
        assert!(!last.has_more());
        assert_eq!(last.next_cursor(), None);
    }
}
