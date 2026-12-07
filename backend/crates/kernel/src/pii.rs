//! Marking personal data so it never reaches logs (CONSTRAINTS: logs never contain PII; PDPL).
//!
//! Two complementary guards:
//! 1. [`Pii<T>`] wraps a value; its `Debug` and `Display` print [`REDACTED`]. The real value is
//!    only reachable through [`Pii::expose`], which is easy to spot in review.
//! 2. Log fields named `pii` or `pii.<anything>` (case-insensitive, e.g. `pii.national_id`,
//!    `PII.Email`) are masked by the JSON log layer (`runtime::telemetry`) whatever their type.
//!
//! Neither guard can inspect free-text log messages, unprefixed field names, or values taken
//! out with `expose()`: never interpolate personal data into a message string, and never log a
//! deserialization error's Display (it contains the input). See context/code-structure.md.

use std::fmt;

/// What logs show in place of personal data.
pub const REDACTED: &str = "[REDACTED]";

/// The log field name (and name prefix before a `.`) that marks personal data.
pub const PII_FIELD_NAME: &str = "pii";

/// A value that is personal data.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct Pii<T>(T);

impl<T> Pii<T> {
    pub const fn new(value: T) -> Self {
        Pii(value)
    }

    /// Access the real value. Every call site is a place where personal data is used on purpose.
    pub const fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Pii<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> fmt::Display for Pii<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

/// True if a log field with this name must be masked: `pii` or `pii.<anything>`,
/// ignoring ASCII case.
pub fn is_pii_field(name: &str) -> bool {
    let prefix_len = PII_FIELD_NAME.len();
    let Some(head) = name.get(..prefix_len) else {
        return false;
    };
    head.eq_ignore_ascii_case(PII_FIELD_NAME)
        && (name.len() == prefix_len || name.as_bytes()[prefix_len] == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_never_show_the_value() {
        let id = Pii::new("1000000001".to_owned());
        assert_eq!(format!("{id}"), REDACTED);
        assert_eq!(format!("{id:?}"), REDACTED);
        assert_eq!(format!("{:?}", Some(&id)), format!("Some({REDACTED})"));
        assert_eq!(id.expose(), "1000000001");
    }

    #[test]
    fn field_name_detection() {
        for masked in [
            "pii",
            "PII",
            "Pii",
            "pii.national_id",
            "PII.national_id",
            "pIi.Email",
        ] {
            assert!(is_pii_field(masked), "should mask {masked}");
        }
        for kept in ["request_id", "api.pii", "piiX", "pii_id", "pi", "", "عربي"] {
            assert!(!is_pii_field(kept), "should keep {kept}");
        }
    }
}
