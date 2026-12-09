//! Build identity baked in at compile time (T-0064, for the T-0053 deployed-SHA check).
//!
//! `APP_VERSION` is read from the BUILD environment (`option_env!`), never at run time: the
//! Dockerfile passes the git commit SHA as a build arg. Unset or empty → `"dev"`.
//!
//! The value is public (it is served by `/health`), so it must be an identifier, not free text:
//! 1–64 characters of `[0-9A-Za-z._-]`. Anything else FAILS THE BUILD (const assertion below), so
//! a wrong build arg can never put arbitrary text into a public response.

/// Fallback when no version is baked in (local `cargo run`, tests).
pub const DEV_VERSION: &str = "dev";

/// Longest accepted version string (a full SHA-256 git object id is 64 hex characters).
pub const MAX_VERSION_LEN: usize = 64;

/// The build version served by `/health` and logged at start-up.
pub const APP_VERSION: &str = resolve(option_env!("APP_VERSION"));

const _: () = assert!(
    is_valid_version(APP_VERSION),
    "APP_VERSION must be 1-64 characters of [0-9A-Za-z._-] (a git SHA or a tag)"
);

/// `None` or empty → `"dev"`; otherwise the value as given (validated by the const assertion).
pub const fn resolve(raw: Option<&'static str>) -> &'static str {
    match raw {
        Some(value) if !value.is_empty() => value,
        _ => DEV_VERSION,
    }
}

/// 1–64 characters, each ASCII alphanumeric, `.`, `_` or `-`.
pub const fn is_valid_version(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_VERSION_LEN {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if !(byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'_' || byte == b'-') {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_or_empty_falls_back_to_dev() {
        assert_eq!(resolve(None), "dev");
        assert_eq!(resolve(Some("")), "dev");
        assert_eq!(resolve(Some("4f2a9c1")), "4f2a9c1");
    }

    #[test]
    fn accepts_shas_and_tags() {
        for ok in [
            "dev",
            "4f2a9c1",
            "4f2a9c1e0b7d3a5f6c8e9d0a1b2c3d4e5f6a7b8c",
            "v1.2.3-rc_1",
            &"a".repeat(64),
        ] {
            assert!(is_valid_version(ok), "{ok}");
        }
    }

    #[test]
    fn rejects_free_text() {
        for bad in [
            "",
            &"a".repeat(65),
            "1 2",
            "abc\n",
            "sha/branch",
            "<script>",
            "postgres://user:pw@host",
            "سلام",
        ] {
            assert!(!is_valid_version(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_baked_in_version_is_valid() {
        assert!(is_valid_version(APP_VERSION));
    }

    #[test]
    fn the_build_env_value_is_what_is_served() {
        match option_env!("APP_VERSION") {
            Some(value) if !value.is_empty() => assert_eq!(APP_VERSION, value),
            _ => assert_eq!(APP_VERSION, DEV_VERSION),
        }
    }
}
