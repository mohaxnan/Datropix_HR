//! Validated names: job kinds, event types, schedule names. Same rule as the database CHECKs
//! (`^[a-z][a-z0-9_.]{0,62}$`), so a value that passes here is never refused by the table.

use std::borrow::Cow;
use std::fmt;

use crate::JobsError;

/// `^[a-z][a-z0-9_.]{0,62}$`, usable in `const` context.
pub const fn is_valid_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 63 || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut index = 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'.') {
            return false;
        }
        index += 1;
    }
    true
}

macro_rules! queue_name {
    ($(#[$meta:meta])* $name:ident, $what:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Cow<'static, str>);

        impl $name {
            /// A name known at compile time. Panics (at compile time in a `const`) when invalid.
            pub const fn from_static(value: &'static str) -> Self {
                assert!(is_valid_name(value), concat!("invalid ", $what));
                $name(Cow::Borrowed(value))
            }

            /// A name read at run time (database, configuration).
            pub fn parse(value: &str) -> Result<Self, JobsError> {
                if is_valid_name(value) {
                    Ok($name(Cow::Owned(value.to_owned())))
                } else {
                    Err(JobsError::InvalidName($what))
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

queue_name!(
    /// What a job does, e.g. `alerts.expiry.scan`. One handler per kind in the worker.
    JobKind,
    "job kind"
);
queue_name!(
    /// A domain event type, e.g. `people.employee.created` (outbox).
    EventType,
    "event type"
);
queue_name!(
    /// The per-tenant name of a recurring job, e.g. `alerts.daily_digest`.
    ScheduleName,
    "schedule name"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_database_rule() {
        for valid in ["a", "jobs.outbox.dispatch", "x_1.y_2", &"a".repeat(63)] {
            assert!(is_valid_name(valid), "{valid}");
        }
        for invalid in [
            "",
            "1a",
            "A",
            "a-b",
            "a b",
            "ä",
            ".a",
            "_a",
            &"a".repeat(64),
        ] {
            assert!(!is_valid_name(invalid), "{invalid}");
        }
    }

    #[test]
    fn parse_refuses_without_echoing_the_value() {
        let error = JobKind::parse("Secret-Value").unwrap_err();
        assert!(matches!(error, JobsError::InvalidName("job kind")));
        assert!(!error.to_string().contains("Secret"));
    }

    #[test]
    fn static_names_are_usable_in_const_context() {
        const KIND: JobKind = JobKind::from_static("demo.echo");
        assert_eq!(KIND.as_str(), "demo.echo");
        assert_eq!(KIND, JobKind::parse("demo.echo").unwrap());
    }
}
